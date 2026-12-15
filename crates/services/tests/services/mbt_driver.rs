//! サービスを spec/batch_reservation_test.qnt と照合するドライバー。保存先は `Backend` で差し替える。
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
    type UnitOfWork: InventoryUnitOfWork;
    type Reader: InventoryReader;

    fn unit_of_work(&self) -> Self::UnitOfWork;
    fn reader(&self) -> Self::Reader;
    /// spec の init と同じ、何もない状態に戻す
    fn reset(&mut self) -> impl Future<Output = anyhow::Result<()>>;
    /// 保存先が期限の判定に使う時刻を進める
    fn advance(&mut self, seconds: u64) -> impl Future<Output = anyhow::Result<()>>;
    /// 在庫、取り置き (保存先の ID ごと)
    fn committed(
        &self,
    ) -> impl Future<Output = anyhow::Result<(BTreeMap<String, u64>, BTreeMap<u64, Reservation>)>>;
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

pub struct ServiceDriver<B: Backend> {
    runtime: Runtime,
    backend: B,
    commands: InventoryCommands<B::UnitOfWork>,
    queries: InventoryQueries<B::Reader>,
    ids: Ids,
    outcome: spec::Outcome,
    now: u64,
    // State::from_driver は &self で呼ばれるので、読んだ状態をここに置いておく
    committed: (BTreeMap<String, u64>, BTreeMap<u64, Reservation>),
}

impl<B: Backend> ServiceDriver<B> {
    pub fn new(connect: impl Future<Output = B>) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let backend = runtime.block_on(connect);
        Self {
            commands: InventoryCommands::new(backend.unit_of_work()),
            queries: InventoryQueries::new(backend.reader()),
            runtime,
            backend,
            ids: Ids::default(),
            outcome: spec::Outcome::Ok,
            now: 0,
            committed: Default::default(),
        }
    }

    /// spec の Outcome にない失敗 (権限や保存先の失敗) は、照合できない状態なので止める
    fn record<T>(&mut self, result: std::result::Result<T, ServiceError>) -> Result<Option<T>> {
        let (outcome, value) = match result {
            Ok(value) => (spec::Outcome::Ok, Some(value)),
            Err(ServiceError::Inventory(error)) => (spec::Outcome::of::<()>(&Err(error)), None),
            Err(other) => anyhow::bail!("not an outcome of the spec: {other:?}"),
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
            let got = self.queries.product(product).await?;
            anyhow::ensure!(
                (got.stock, got.available) == (expected, expected - held),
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
                let page = self
                    .queries
                    .reservations(&member(user.to_owned()), after, Some(2))
                    .await?;
                got.extend(
                    page.items
                        .into_iter()
                        .map(|v| (v.id, v.product, v.quantity, v.state)),
                );
                match page.next {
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

// spec/inventory_test.qnt の USERS。照会は持ち主ごとなので、全員の一覧を確かめる
const USERS: [&str; 2] = ["alice", "bob"];

// spec の入荷は管理者の操作で、誰が行うかを持たない。取り置きの利用者は spec の USERS の一般利用者
fn admin() -> User {
    User {
        id: UserId::restore("admin".to_owned()),
        role: Role::Admin,
    }
}

fn member(id: String) -> User {
    User {
        id: UserId::restore(id),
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

impl<B: Backend> State<ServiceDriver<B>> for spec::Inventory {
    fn from_driver(driver: &ServiceDriver<B>) -> Result<Self> {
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

impl<B: Backend> Driver for ServiceDriver<B> {
    type State = spec::Inventory;

    fn step(&mut self, step: &Step) -> Result {
        self.apply(step)?;
        self.refresh()
    }
}

impl<B: Backend> ServiceDriver<B> {
    fn apply(&mut self, step: &Step) -> Result {
        switch!(step {
            init => {
                self.runtime.block_on(self.backend.reset())?;
                self.ids = Ids::default();
                self.outcome = spec::Outcome::Ok;
                self.now = 0;
            },
            doRestock(product: String, quantity: u64) => {
                let result = self.runtime.block_on(self.commands.restock(&admin(), &product, quantity));
                self.record(result)?;
            },
            doReserve(user: String, product: String, quantity: u64) => {
                let request = ReservationRequest { product, quantity };
                let result = self.runtime.block_on(self.commands.reserve(&member(user), &request));
                if let Some(id) = self.record(result)? {
                    self.ids.0.push(id);
                }
            },
            doReserveBatch(user: String, n: usize, a: Item, b: Item, c: Item) => {
                let requests: Vec<ReservationRequest> = [a, b, c]
                    .into_iter()
                    .take(n)
                    .map(|item| ReservationRequest { product: item.product, quantity: item.quantity })
                    .collect();
                let result = self.runtime.block_on(self.commands.reserve_batch(&member(user), &requests));
                if let Some(ids) = self.record(result)? {
                    self.ids.0.extend(ids);
                }
            },
            doConfirm(user: String, id: u64) => {
                let id = self.ids.to_backend(id);
                let result = self.runtime.block_on(self.commands.confirm(&member(user), id));
                self.record(result)?;
            },
            doCancel(user: String, id: u64) => {
                let id = self.ids.to_backend(id);
                let result = self.runtime.block_on(self.commands.cancel(&member(user), id));
                self.record(result)?;
            },
            doTick(seconds: u64) => {
                self.runtime.block_on(self.backend.advance(seconds))?;
                self.now += seconds;
            },
        })
    }
}
