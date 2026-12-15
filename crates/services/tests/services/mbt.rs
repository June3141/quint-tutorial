//! サービスを spec/batch_reservation_test.qnt と照合する。ドメインの MBT が確かめない、
//! まとめての取り置きと、サービスがドメインの前後に足す確かめ (数量 0 を在庫より先に拒むこと等) を見る。
//! 保存先はメモリ上の fake なので、SQL とロックは照合しない
use quint_connect::{Driver, Result, State, Step, quint_run, switch};
use serde::Deserialize;
use serde::de::IgnoredAny;
use stock_reservation_domain::inventory::Status;
use stock_reservation_domain::user::{Role, User, UserId};
use stock_reservation_services::ServiceError;
use stock_reservation_services::inventory::{InventoryCommands, ReservationRequest};
use tokio::runtime::Runtime;

use crate::fake::FakeInventory;

// spec の状態の型はドメインの MBT と同じものを使う。別に持つと、spec に足した変数を片方だけ受け損ねる
#[path = "../../../domain/tests/mbt/spec.rs"]
mod spec;

/// spec の Item。まとめての取り置きの 1 要素
#[derive(Deserialize)]
struct Item {
    product: String,
    quantity: u64,
}

struct ServiceDriver {
    runtime: Runtime,
    store: FakeInventory,
    commands: InventoryCommands<FakeInventory>,
    outcome: spec::Outcome,
    now: u64,
}

impl Default for ServiceDriver {
    fn default() -> Self {
        let store = FakeInventory::default();
        Self {
            runtime: tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("runtime"),
            commands: InventoryCommands::new(store.clone()),
            store,
            outcome: spec::Outcome::Ok,
            now: 0,
        }
    }
}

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

impl ServiceDriver {
    /// spec の Outcome にない失敗 (権限や保存先の失敗) は、照合できない状態なので止める
    fn record<T>(&mut self, result: std::result::Result<T, ServiceError>) -> Result {
        self.outcome = match result {
            Ok(_) => spec::Outcome::Ok,
            Err(ServiceError::Inventory(error)) => spec::Outcome::of::<()>(&Err(error)),
            Err(other) => anyhow::bail!("not an outcome of the spec: {other:?}"),
        };
        Ok(())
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

impl State<ServiceDriver> for spec::Inventory {
    fn from_driver(driver: &ServiceDriver) -> Result<Self> {
        let (stock, reservations, next_id) = driver.store.committed();
        Ok(Self {
            stock,
            next_id,
            reservations: reservations
                .into_iter()
                .map(|(id, reservation)| {
                    (
                        id,
                        spec::Reservation {
                            owner: reservation.owner.as_str().to_owned(),
                            product: reservation.product,
                            quantity: reservation.quantity,
                            status: reservation.status.into(),
                            expires_at: reservation.expires_at,
                        },
                    )
                })
                .collect(),
            outcome: driver.outcome.clone(),
            now: driver.now,
            restocked: IgnoredAny,
        })
    }
}

impl Driver for ServiceDriver {
    type State = spec::Inventory;

    fn step(&mut self, step: &Step) -> Result {
        switch!(step {
            init => *self = Self::default(),
            doRestock(product: String, quantity: u64) => {
                let result = self.runtime.block_on(self.commands.restock(&admin(), &product, quantity));
                self.record(result)?;
            },
            doReserve(user: String, product: String, quantity: u64) => {
                let request = ReservationRequest { product, quantity };
                let result = self.runtime.block_on(self.commands.reserve(&member(user), &request));
                self.record(result)?;
            },
            doReserveBatch(user: String, n: usize, a: Item, b: Item, c: Item) => {
                let requests: Vec<ReservationRequest> = [a, b, c]
                    .into_iter()
                    .take(n)
                    .map(|item| ReservationRequest { product: item.product, quantity: item.quantity })
                    .collect();
                let result = self.runtime.block_on(self.commands.reserve_batch(&member(user), &requests));
                self.record(result)?;
            },
            doConfirm(user: String, id: u64) => {
                let result = self.runtime.block_on(self.commands.confirm(&member(user), id));
                self.record(result)?;
            },
            doCancel(user: String, id: u64) => {
                let result = self.runtime.block_on(self.commands.cancel(&member(user), id));
                self.record(result)?;
            },
            doTick(seconds: u64) => {
                self.store.advance(seconds);
                self.now += seconds;
            },
        })
    }
}

#[quint_run(
    spec = "../../spec/batch_reservation_test.qnt",
    main = "batchReservationTest",
    step = "batchStep",
    max_samples = 400
)]
fn simulation() -> impl Driver {
    ServiceDriver::default()
}
