//! 利用者の操作を PostgreSQL の保存先で spec/users/users_test.qnt と照合する。
//! トークンの発行・ハッシュでの照合・期限・削除の SQL を照合する。
//! 操作の呼び方 (サービスを直接か、HTTP 越しか) は `UsersApi` で差し替える
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use quint_connect::{Driver, Result, State, Step, quint_run, switch};
use serde::Deserialize;
use stock_reservation_api::domain::user::{Role, User, UserError};
use stock_reservation_api::infrastructure::postgres::PgUserRepository;
use stock_reservation_api::services::ServiceError;
use stock_reservation_api::services::users::UserService;
use tokio::runtime::Runtime;

use super::Postgres;

#[derive(Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(tag = "tag")]
pub enum SpecRole {
    Admin,
    Member,
}

impl From<SpecRole> for Role {
    fn from(role: SpecRole) -> Self {
        match role {
            SpecRole::Admin => Role::Admin,
            SpecRole::Member => Role::Member,
        }
    }
}

#[derive(Deserialize, Debug, PartialEq, Eq, Clone, Default)]
#[serde(tag = "tag")]
pub enum Outcome {
    #[default]
    Ok,
    Unauthorized,
    Forbidden,
    AlreadyExists,
    NotFound,
    CannotDeleteSelf,
    LastAdmin,
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SpecUser {
    role: SpecRole,
    token: u64,
    expires_at: u64,
    deleted: bool,
}

// spec の変数はすべてここで受ける。知らない変数を黙って捨てると、spec に足した変数が比べられないまま MBT が通る
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Users {
    users: BTreeMap<String, SpecUser>,
    next_token: u64,
    now: u64,
    outcome: Outcome,
    authenticated: String,
}

/// spec の Outcome か、照合を止める失敗かを分ける。外側の Err は照合を止め、内側の Err は spec の拒否として比べる
pub type Answer<T> = Result<std::result::Result<T, Outcome>>;

/// spec の利用者の操作の呼び方。token は操作する人のトークンで、発行したトークンを返す
pub trait UsersApi {
    fn create_admin(&self, id: &str) -> impl Future<Output = Answer<String>>;
    fn register(
        &self,
        token: &str,
        id: &str,
        role: SpecRole,
    ) -> impl Future<Output = Answer<String>>;
    fn reissue(&self, token: &str, id: &str) -> impl Future<Output = Answer<String>>;
    fn delete(&self, token: &str, id: &str) -> impl Future<Output = Answer<()>>;
    /// トークンの持ち主の ID
    fn authenticate(&self, token: &str) -> impl Future<Output = Answer<String>>;
}

/// サービスを直接呼ぶ
pub struct ServiceUsers(UserService<PgUserRepository>);

impl ServiceUsers {
    pub fn new(db: &Postgres) -> Self {
        Self(UserService::new(PgUserRepository::new(db.pool.clone())))
    }

    /// 操作する人をトークンから引き、引けなければ Unauthorized にする。API の認証と同じ順
    async fn as_actor<T>(
        &self,
        token: &str,
        operation: impl AsyncFnOnce(
            &UserService<PgUserRepository>,
            User,
        ) -> std::result::Result<T, ServiceError>,
    ) -> Answer<T> {
        let Some(actor) = self.0.authenticate(token).await? else {
            return Ok(Err(Outcome::Unauthorized));
        };
        answer(operation(&self.0, actor).await)
    }
}

/// spec の Outcome にない失敗 (保存先の失敗や ID の誤り) は、照合できない状態なので止める
fn answer<T>(result: std::result::Result<T, ServiceError>) -> Answer<T> {
    let outcome = match result {
        Ok(value) => return Ok(Ok(value)),
        Err(ServiceError::Forbidden) => Outcome::Forbidden,
        Err(ServiceError::User(UserError::AlreadyExists)) => Outcome::AlreadyExists,
        Err(ServiceError::User(UserError::NotFound)) => Outcome::NotFound,
        Err(ServiceError::User(UserError::CannotDeleteSelf)) => Outcome::CannotDeleteSelf,
        Err(ServiceError::User(UserError::LastAdmin)) => Outcome::LastAdmin,
        Err(other) => anyhow::bail!("not an outcome of the spec: {other:?}"),
    };
    Ok(Err(outcome))
}

impl UsersApi for ServiceUsers {
    async fn create_admin(&self, id: &str) -> Answer<String> {
        Ok(answer(self.0.create_admin(id.to_owned()).await)?.map(|issued| issued.token))
    }

    async fn register(&self, token: &str, id: &str, role: SpecRole) -> Answer<String> {
        let issued = self
            .as_actor(token, async |service, actor| {
                service.register(&actor, id.to_owned(), role.into()).await
            })
            .await?;
        Ok(issued.map(|issued| issued.token))
    }

    async fn reissue(&self, token: &str, id: &str) -> Answer<String> {
        let issued = self
            .as_actor(token, async |service, actor| {
                service.reissue_token(&actor, id.to_owned()).await
            })
            .await?;
        Ok(issued.map(|issued| issued.token))
    }

    async fn delete(&self, token: &str, id: &str) -> Answer<()> {
        self.as_actor(token, async |service, actor| {
            service.delete(&actor, id.to_owned()).await
        })
        .await
    }

    async fn authenticate(&self, token: &str) -> Answer<String> {
        Ok(match self.0.authenticate(token).await? {
            Some(user) => Ok(user.id.as_str().to_owned()),
            None => Err(Outcome::Unauthorized),
        })
    }
}

pub struct UsersDriver<A> {
    runtime: Runtime,
    db: Postgres,
    api: A,
    // spec のトークンの番号 0, 1, 2, ... に当たる、発行されたトークンの文字列
    tokens: Vec<String>,
    outcome: Outcome,
    authenticated: String,
    // State::from_driver は &self で呼ばれるので、読んだ状態をここに置いておく
    users: BTreeMap<String, SpecUser>,
}

// spec が「まだ発行していないトークン」として選ぶ番号に当てる。どの利用者のトークンとも一致しない
const UNISSUED: &str = "never-issued";

impl<A: UsersApi> UsersDriver<A> {
    pub fn new(api: impl FnOnce(&Postgres) -> A) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let db = runtime.block_on(Postgres::connect());
        Self {
            api: api(&db),
            runtime,
            db,
            tokens: Vec::new(),
            outcome: Outcome::Ok,
            authenticated: String::new(),
            users: BTreeMap::new(),
        }
    }

    fn token(&self, number: u64) -> &str {
        self.tokens
            .get(number as usize)
            .map_or(UNISSUED, String::as_str)
    }

    fn record<T>(&mut self, answer: Answer<T>) -> Result<Option<T>> {
        let (outcome, value) = match answer? {
            Ok(value) => (Outcome::Ok, Some(value)),
            Err(outcome) => (outcome, None),
        };
        self.outcome = outcome;
        Ok(value)
    }

    fn apply(&mut self, step: &Step) -> Result {
        // spec の authenticated は直前の認証の結果で、時刻を進める手だけはそのまま残す
        let last_authenticated = std::mem::take(&mut self.authenticated);
        switch!(step {
            init => {
                self.db.now.store(0, Ordering::SeqCst);
                self.runtime.block_on(sqlx::raw_sql("TRUNCATE reservations, products, users").execute(&self.db.pool))?;
                self.tokens.clear();
                self.outcome = Outcome::Ok;
            },
            doCreateAdmin(id: String) => {
                let answer = self.runtime.block_on(self.api.create_admin(&id));
                let issued = self.record(answer)?;
                self.tokens.extend(issued);
            },
            doRegister(token: u64, id: String, role: SpecRole) => {
                let answer = self.runtime.block_on(self.api.register(self.token(token), &id, role));
                let issued = self.record(answer)?;
                self.tokens.extend(issued);
            },
            doReissue(token: u64, id: String) => {
                let answer = self.runtime.block_on(self.api.reissue(self.token(token), &id));
                let issued = self.record(answer)?;
                self.tokens.extend(issued);
            },
            doDelete(token: u64, id: String) => {
                let answer = self.runtime.block_on(self.api.delete(self.token(token), &id));
                self.record(answer)?;
            },
            doAuthenticate(token: u64) => {
                let answer = self.runtime.block_on(self.api.authenticate(self.token(token)));
                self.authenticated = self.record(answer)?.unwrap_or_default();
            },
            doTick(seconds: u64) => {
                self.authenticated = last_authenticated;
                self.db.now.fetch_add(seconds, Ordering::SeqCst);
            },
        })
    }

    /// トークンはハッシュしか保存されないので、発行したトークンのうちどれのハッシュかで番号を引く
    fn refresh(&mut self) -> Result {
        let rows: Vec<(String, bool, Option<i64>, i64, bool)> = self.runtime.block_on(
            sqlx::query_as(
                "SELECT id, admin,
                        (SELECT number - 1 FROM unnest($1::text[]) WITH ORDINALITY AS issued(token, number)
                         WHERE sha256(convert_to(issued.token, 'UTF8')) = users.token_hash),
                        token_expires_at, deleted_at IS NOT NULL
                 FROM users",
            )
            .bind(&self.tokens)
            .fetch_all(&self.db.pool),
        )?;
        self.users = rows
            .into_iter()
            .map(|(id, admin, token, expires_at, deleted)| {
                let token = token.ok_or_else(|| {
                    anyhow::anyhow!("token of {id} was not returned by any issue")
                })?;
                Ok((
                    id,
                    SpecUser {
                        role: if admin {
                            SpecRole::Admin
                        } else {
                            SpecRole::Member
                        },
                        token: token as u64,
                        expires_at: expires_at as u64,
                        deleted,
                    },
                ))
            })
            .collect::<Result<_>>()?;
        Ok(())
    }
}

impl<A: UsersApi> State<UsersDriver<A>> for Users {
    fn from_driver(driver: &UsersDriver<A>) -> Result<Self> {
        Ok(Self {
            users: driver
                .users
                .iter()
                .map(|(id, user)| {
                    (
                        id.clone(),
                        SpecUser {
                            role: user.role,
                            token: user.token,
                            expires_at: user.expires_at,
                            deleted: user.deleted,
                        },
                    )
                })
                .collect(),
            next_token: driver.tokens.len() as u64,
            now: driver.db.now.load(Ordering::SeqCst),
            outcome: driver.outcome.clone(),
            authenticated: driver.authenticated.clone(),
        })
    }
}

impl<A: UsersApi> Driver for UsersDriver<A> {
    type State = Users;

    fn step(&mut self, step: &Step) -> Result {
        self.apply(step)?;
        self.refresh()
    }
}

#[quint_run(
    spec = "spec/users/users_test.qnt",
    main = "usersTest",
    max_samples = 100
)]
fn users_simulation() -> impl Driver {
    UsersDriver::new(ServiceUsers::new)
}
