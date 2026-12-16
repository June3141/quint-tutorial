//! 利用者のサービスを PostgreSQL の保存先で spec/users_test.qnt と照合する。
//! トークンの発行・ハッシュでの照合・期限・削除の SQL を照合する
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
enum SpecRole {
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
enum Outcome {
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
struct Users {
    users: BTreeMap<String, SpecUser>,
    next_token: u64,
    now: u64,
    outcome: Outcome,
    authenticated: String,
}

struct UsersDriver {
    runtime: Runtime,
    db: Postgres,
    service: UserService<PgUserRepository>,
    // spec のトークンの番号 0, 1, 2, ... に当たる、発行されたトークンの文字列
    tokens: Vec<String>,
    outcome: Outcome,
    authenticated: String,
    // State::from_driver は &self で呼ばれるので、読んだ状態をここに置いておく
    users: BTreeMap<String, SpecUser>,
}

// spec が「まだ発行していないトークン」として選ぶ番号に当てる。どの利用者のトークンとも一致しない
const UNISSUED: &str = "never-issued";

impl UsersDriver {
    fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let db = runtime.block_on(Postgres::connect());
        Self {
            service: UserService::new(PgUserRepository::new(db.pool.clone())),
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

    fn actor(&self, token: u64) -> Result<Option<User>> {
        Ok(self
            .runtime
            .block_on(self.service.authenticate(self.token(token)))?)
    }

    /// spec の Outcome にない失敗 (保存先の失敗や ID の誤り) は、照合できない状態なので止める
    fn record<T>(&mut self, result: std::result::Result<T, ServiceError>) -> Result<Option<T>> {
        let (outcome, value) = match result {
            Ok(value) => (Outcome::Ok, Some(value)),
            Err(ServiceError::Forbidden) => (Outcome::Forbidden, None),
            Err(ServiceError::User(UserError::AlreadyExists)) => (Outcome::AlreadyExists, None),
            Err(ServiceError::User(UserError::NotFound)) => (Outcome::NotFound, None),
            Err(ServiceError::User(UserError::CannotDeleteSelf)) => {
                (Outcome::CannotDeleteSelf, None)
            }
            Err(ServiceError::User(UserError::LastAdmin)) => (Outcome::LastAdmin, None),
            Err(other) => anyhow::bail!("not an outcome of the spec: {other:?}"),
        };
        self.outcome = outcome;
        Ok(value)
    }

    /// 操作する人をトークンから引き、引けなければ Unauthorized にする。API の認証と同じ順
    fn as_actor<T>(
        &mut self,
        token: u64,
        operation: impl AsyncFnOnce(
            &UserService<PgUserRepository>,
            User,
        ) -> std::result::Result<T, ServiceError>,
    ) -> Result<Option<T>> {
        let Some(actor) = self.actor(token)? else {
            self.outcome = Outcome::Unauthorized;
            return Ok(None);
        };
        let result = self.runtime.block_on(operation(&self.service, actor));
        self.record(result)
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
                let result = self.runtime.block_on(self.service.create_admin(id));
                if let Some(issued) = self.record(result)? {
                    self.tokens.push(issued.token);
                }
            },
            doRegister(token: u64, id: String, role: SpecRole) => {
                let issued = self.as_actor(token, async |service, actor| service.register(&actor, id, role.into()).await)?;
                self.tokens.extend(issued.map(|issued| issued.token));
            },
            doReissue(token: u64, id: String) => {
                let issued = self.as_actor(token, async |service, actor| service.reissue_token(&actor, id).await)?;
                self.tokens.extend(issued.map(|issued| issued.token));
            },
            doDelete(token: u64, id: String) => {
                self.as_actor(token, async |service, actor| service.delete(&actor, id).await)?;
            },
            doAuthenticate(token: u64) => {
                match self.actor(token)? {
                    Some(user) => {
                        self.outcome = Outcome::Ok;
                        self.authenticated = user.id.as_str().to_owned();
                    }
                    None => self.outcome = Outcome::Unauthorized,
                }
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

impl State<UsersDriver> for Users {
    fn from_driver(driver: &UsersDriver) -> Result<Self> {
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

impl Driver for UsersDriver {
    type State = Users;

    fn step(&mut self, step: &Step) -> Result {
        self.apply(step)?;
        self.refresh()
    }
}

#[quint_run(spec = "spec/users_test.qnt", main = "usersTest", max_samples = 100)]
fn users_simulation() -> impl Driver {
    UsersDriver::new()
}
