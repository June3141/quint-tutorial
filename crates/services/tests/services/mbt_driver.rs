//! 在庫の操作を spec/inventory/batch_reservation_test.qnt と照合するドライバー。
//! 保存先は `Backend`、操作の呼び方 (サービスを直接か、HTTP 越しか) は `Api` で差し替える。
//! サービスのテスト (メモリ上の保存先) と、ルートの PostgreSQL の MBT が `#[path]` で共有する。
//! 共有する側は、spec の状態の型を `spec` モジュールとして先に置く
use std::collections::BTreeMap;

use quint_connect::{Driver, Result, State, Step, switch};
use serde::Deserialize;
use serde::de::IgnoredAny;
use stock_reservation_domain::inventory::{Reservation, Status};
use stock_reservation_domain::user::{Role, User, UserId};
use stock_reservation_services::ServiceError;
use stock_reservation_services::inventory::{
    InventoryCommands, InventoryQueries, ReservationRequest, ReservationState,
};
use stock_reservation_services::ports::{InventoryReader, InventoryUnitOfWork};
use tokio::runtime::Runtime;

use super::spec;

/// spec の操作を受ける保存先。状態はコミット済みのものだけを返す
pub trait Backend: Sized {
    /// spec の init と同じ、何もない状態に戻す
    fn reset(&mut self) -> impl Future<Output = anyhow::Result<()>>;
    /// 保存先が期限の判定に使う時刻を進める
    fn advance(&mut self, seconds: u64) -> impl Future<Output = anyhow::Result<()>>;
    /// 在庫、取り置き (保存先の ID ごと)
    fn committed(
        &self,
    ) -> impl Future<Output = anyhow::Result<(BTreeMap<String, u64>, BTreeMap<u64, Reservation>)>>;
}

/// spec の Outcome か、照合を止める失敗 (spec にない拒否や保存先の失敗) かを分ける。
/// 外側の Err は照合を止め、内側の Err は spec の拒否として比べる
pub type Answer<T> = Result<std::result::Result<T, spec::Outcome>>;

/// 一覧の 1 件。ID、商品、数量、照会した時点の状態
pub type Listed = (u64, String, u64, ReservationState);

/// spec の操作と照会の呼び方。入荷は管理者が、それ以外は user が行う
pub trait Api {
    fn restock(&self, product: &str, quantity: u64) -> impl Future<Output = Answer<()>>;
    fn reserve(
        &self,
        user: &str,
        product: &str,
        quantity: u64,
    ) -> impl Future<Output = Answer<u64>>;
    fn reserve_batch(
        &self,
        user: &str,
        items: &[(String, u64)],
    ) -> impl Future<Output = Answer<Vec<u64>>>;
    fn confirm(&self, user: &str, id: u64) -> impl Future<Output = Answer<()>>;
    fn cancel(&self, user: &str, id: u64) -> impl Future<Output = Answer<()>>;
    /// 在庫数と販売可能数
    fn product(&self, product: &str) -> impl Future<Output = Result<(u64, u64)>>;
    /// 自分の取り置きの 1 ページと、続きを読むときの after
    fn reservations(
        &self,
        user: &str,
        after: Option<u64>,
        limit: usize,
    ) -> impl Future<Output = Result<(Vec<Listed>, Option<u64>)>>;
}

/// サービスを直接呼ぶ。spec の Outcome にない拒否 (権限など) は照合を止める
pub struct ServiceApi<U, R> {
    commands: InventoryCommands<U>,
    queries: InventoryQueries<R>,
}

impl<U: InventoryUnitOfWork, R: InventoryReader> ServiceApi<U, R> {
    pub fn new(unit_of_work: U, reader: R) -> Self {
        Self {
            commands: InventoryCommands::new(unit_of_work),
            queries: InventoryQueries::new(reader),
        }
    }
}

fn answer<T>(result: std::result::Result<T, ServiceError>) -> Answer<T> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(ServiceError::Inventory(error)) => Ok(Err(spec::Outcome::of::<()>(&Err(error)))),
        Err(other) => anyhow::bail!("not an outcome of the spec: {other:?}"),
    }
}

fn requests(items: &[(String, u64)]) -> Vec<ReservationRequest> {
    items
        .iter()
        .map(|(product, quantity)| ReservationRequest {
            product: product.clone(),
            quantity: *quantity,
        })
        .collect()
}

impl<U: InventoryUnitOfWork, R: InventoryReader> Api for ServiceApi<U, R> {
    async fn restock(&self, product: &str, quantity: u64) -> Answer<()> {
        answer(self.commands.restock(&admin(), product, quantity).await)
    }

    async fn reserve(&self, user: &str, product: &str, quantity: u64) -> Answer<u64> {
        let request = ReservationRequest {
            product: product.to_owned(),
            quantity,
        };
        answer(self.commands.reserve(&member(user), &request).await)
    }

    async fn reserve_batch(&self, user: &str, items: &[(String, u64)]) -> Answer<Vec<u64>> {
        answer(
            self.commands
                .reserve_batch(&member(user), &requests(items))
                .await,
        )
    }

    async fn confirm(&self, user: &str, id: u64) -> Answer<()> {
        answer(self.commands.confirm(&member(user), id).await)
    }

    async fn cancel(&self, user: &str, id: u64) -> Answer<()> {
        answer(self.commands.cancel(&member(user), id).await)
    }

    async fn product(&self, product: &str) -> Result<(u64, u64)> {
        let got = self.queries.product(product).await?;
        Ok((got.stock, got.available))
    }

    async fn reservations(
        &self,
        user: &str,
        after: Option<u64>,
        limit: usize,
    ) -> Result<(Vec<Listed>, Option<u64>)> {
        let page = self
            .queries
            .reservations(&member(user), after, Some(limit))
            .await?;
        let items = page
            .items
            .into_iter()
            .map(|v| (v.id, v.product, v.quantity, v.state))
            .collect();
        Ok((items, page.next))
    }
}

/// spec の ID 0, 1, 2, ... に当たる保存先の ID。PostgreSQL は拒否された取り置きでもシーケンスを進めるので、
/// spec の nextId と保存先の ID はずれる。spec を保存先の採番に合わせず、ここで対応づける
#[derive(Default)]
struct Ids(Vec<u64>);

impl Ids {
    // spec が「まだ発行していない ID」として選ぶ nextId に当てる。どの保存先でも取り置きを持たない
    const UNISSUED: u64 = u64::MAX;

    fn to_backend(&self, spec_id: u64) -> u64 {
        self.0
            .get(spec_id as usize)
            .copied()
            .unwrap_or(Self::UNISSUED)
    }

    fn to_spec(&self, backend_id: u64) -> Option<u64> {
        self.0
            .iter()
            .position(|&id| id == backend_id)
            .map(|i| i as u64)
    }
}

/// spec の Item。まとめての取り置きの 1 要素
#[derive(Deserialize)]
pub struct Item {
    product: String,
    quantity: u64,
}

pub struct ServiceDriver<B, A> {
    runtime: Runtime,
    backend: B,
    api: A,
    ids: Ids,
    outcome: spec::Outcome,
    now: u64,
    // State::from_driver は &self で呼ばれるので、読んだ状態をここに置いておく
    committed: (BTreeMap<String, u64>, BTreeMap<u64, Reservation>),
}

impl<B: Backend, A: Api> ServiceDriver<B, A> {
    pub fn new(connect: impl Future<Output = B>, api: impl FnOnce(&B) -> A) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let backend = runtime.block_on(connect);
        Self {
            api: api(&backend),
            runtime,
            backend,
            ids: Ids::default(),
            outcome: spec::Outcome::Ok,
            now: 0,
            committed: Default::default(),
        }
    }

    fn record<T>(&mut self, answer: Answer<T>) -> Result<Option<T>> {
        let (outcome, value) = match answer? {
            Ok(value) => (spec::Outcome::Ok, Some(value)),
            Err(outcome) => (outcome, None),
        };
        self.outcome = outcome;
        Ok(value)
    }

    fn refresh(&mut self) -> Result {
        self.committed = self.runtime.block_on(self.backend.committed())?;
        self.runtime.block_on(self.check_queries())
    }

    /// 照会がコミット済みの状態と合うかを確かめる。spec は照会を持たないので、
    /// 期待する値は spec の available と同じ定義でコミット済みの状態から作る。
    /// 照会の計算はドメインに任せているので、ここで見るのは保存先が読む行と時刻である
    async fn check_queries(&self) -> Result {
        let (stock, reservations) = &self.committed;
        let is_active = |r: &Reservation| r.status == Status::Reserved && r.expires_at > self.now;

        // 入荷したことのない商品も、在庫 0 として照会できる
        let products = stock.keys().map(String::as_str).chain(["never-stocked"]);
        for product in products {
            let held: u64 = reservations
                .values()
                .filter(|r| r.product == product && is_active(r))
                .map(|r| r.quantity)
                .sum();
            let expected = stock.get(product).copied().unwrap_or(0);
            let got = self.api.product(product).await?;
            anyhow::ensure!(
                got == (expected, expected - held),
                "product {product}: queried {got:?}, committed stock {expected} with {held} held"
            );
        }

        for user in USERS {
            let expected: Vec<_> = reservations
                .iter()
                .filter(|(_, r)| r.owner.as_str() == user)
                .map(|(&id, r)| {
                    let state = match r.status {
                        Status::Reserved if !is_active(r) => ReservationState::Expired,
                        Status::Reserved => ReservationState::Reserved,
                        Status::Confirmed => ReservationState::Confirmed,
                        Status::Cancelled => ReservationState::Cancelled,
                    };
                    (id, r.product.clone(), r.quantity, state)
                })
                .collect();
            // 1 ページを小さくして、区切りをまたいでも抜けや重複がないことも見る
            let mut got = Vec::new();
            let mut after = None;
            loop {
                let (items, next) = self.api.reservations(user, after, 2).await?;
                got.extend(items);
                match next {
                    Some(next) => after = Some(next),
                    None => break,
                }
            }
            anyhow::ensure!(
                got == expected,
                "reservations of {user}: queried {got:?}, committed {expected:?}"
            );
        }
        Ok(())
    }
}

// spec/inventory/inventory_test.qnt の USERS。照会は持ち主ごとなので、全員の一覧を確かめる
const USERS: [&str; 2] = ["alice", "bob"];

// spec の入荷は管理者の操作で、誰が行うかを持たない。取り置きの利用者は spec の USERS の一般利用者
fn admin() -> User {
    User {
        id: UserId::restore("admin".to_owned()),
        role: Role::Admin,
    }
}

fn member(id: &str) -> User {
    User {
        id: UserId::restore(id.to_owned()),
        role: Role::Member,
    }
}

impl From<Status> for spec::Status {
    fn from(status: Status) -> Self {
        match status {
            Status::Reserved => spec::Status::Reserved,
            Status::Confirmed => spec::Status::Confirmed,
            Status::Cancelled => spec::Status::Cancelled,
        }
    }
}

impl<B: Backend, A: Api> State<ServiceDriver<B, A>> for spec::Inventory {
    fn from_driver(driver: &ServiceDriver<B, A>) -> Result<Self> {
        let (stock, reservations) = driver.committed.clone();
        let reservations = reservations
            .into_iter()
            .map(|(id, reservation)| {
                let id = driver.ids.to_spec(id).ok_or_else(|| {
                    anyhow::anyhow!("reservation {id} was not returned by any reserve")
                })?;
                Ok((
                    id,
                    spec::Reservation {
                        owner: reservation.owner.as_str().to_owned(),
                        product: reservation.product,
                        quantity: reservation.quantity,
                        status: reservation.status.into(),
                        expires_at: reservation.expires_at,
                    },
                ))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            stock,
            reservations,
            next_id: driver.ids.0.len() as u64,
            outcome: driver.outcome.clone(),
            now: driver.now,
            restocked: IgnoredAny,
        })
    }
}

impl<B: Backend, A: Api> Driver for ServiceDriver<B, A> {
    type State = spec::Inventory;

    fn step(&mut self, step: &Step) -> Result {
        self.apply(step)?;
        self.refresh()
    }
}

impl<B: Backend, A: Api> ServiceDriver<B, A> {
    fn apply(&mut self, step: &Step) -> Result {
        switch!(step {
            init => {
                self.runtime.block_on(self.backend.reset())?;
                self.ids = Ids::default();
                self.outcome = spec::Outcome::Ok;
                self.now = 0;
            },
            doRestock(product: String, quantity: u64) => {
                let answer = self.runtime.block_on(self.api.restock(&product, quantity));
                self.record(answer)?;
            },
            doReserve(user: String, product: String, quantity: u64) => {
                let answer = self.runtime.block_on(self.api.reserve(&user, &product, quantity));
                if let Some(id) = self.record(answer)? {
                    self.ids.0.push(id);
                }
            },
            doReserveBatch(user: String, n: usize, a: Item, b: Item, c: Item) => {
                let items: Vec<(String, u64)> = [a, b, c]
                    .into_iter()
                    .take(n)
                    .map(|item| (item.product, item.quantity))
                    .collect();
                let answer = self.runtime.block_on(self.api.reserve_batch(&user, &items));
                if let Some(ids) = self.record(answer)? {
                    self.ids.0.extend(ids);
                }
            },
            doConfirm(user: String, id: u64) => {
                let id = self.ids.to_backend(id);
                let answer = self.runtime.block_on(self.api.confirm(&user, id));
                self.record(answer)?;
            },
            doCancel(user: String, id: u64) => {
                let id = self.ids.to_backend(id);
                let answer = self.runtime.block_on(self.api.cancel(&user, id));
                self.record(answer)?;
            },
            doTick(seconds: u64) => {
                self.runtime.block_on(self.backend.advance(seconds))?;
                self.now += seconds;
            },
        })
    }
}
