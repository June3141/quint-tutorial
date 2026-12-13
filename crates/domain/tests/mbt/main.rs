mod spec;

use quint_connect::{Driver, Result, State, Step, quint_run, switch};
use serde::de::IgnoredAny;
use stock_reservation_domain::inventory::{Inventory, InventoryError, Reservation, Status};
use stock_reservation_domain::user::UserId;

#[derive(Default)]
struct InventoryDriver {
    inventory: Inventory,
    // 直前の操作の結果。戻り値を捨てると、状態を変えない拒否どうし (NotFound と NotReserved など) を区別できない
    outcome: spec::Outcome,
    // ドメインは時刻を持たず、操作ごとに受け取る。spec の now に当たる時計をドライバが持つ
    now: u64,
}

impl InventoryDriver {
    fn record<T>(&mut self, result: std::result::Result<T, InventoryError>) {
        self.outcome = match result {
            Ok(_) => spec::Outcome::Ok,
            Err(InventoryError::InvalidQuantity) => spec::Outcome::InvalidQuantity,
            Err(InventoryError::NotFound { .. }) => spec::Outcome::NotFound,
            Err(InventoryError::NotReserved { .. }) => spec::Outcome::NotReserved,
            Err(InventoryError::AvailableShortage { .. }) => spec::Outcome::AvailableShortage,
            Err(InventoryError::StockLimitExceeded { .. }) => spec::Outcome::StockLimitExceeded,
            Err(InventoryError::Expired { .. }) => spec::Outcome::Expired,
        };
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

impl From<&Reservation> for spec::Reservation {
    fn from(reservation: &Reservation) -> Self {
        Self {
            owner: reservation.owner.as_str().to_owned(),
            product: reservation.product.clone(),
            quantity: reservation.quantity,
            status: spec::Status::from(reservation.status),
            expires_at: reservation.expires_at,
        }
    }
}

impl State<InventoryDriver> for spec::Inventory {
    fn from_driver(driver: &InventoryDriver) -> Result<Self> {
        let inventory = &driver.inventory;

        Ok(Self {
            stock: inventory.stock().clone(),
            next_id: inventory.next_id(),
            reservations: inventory
                .reservations()
                .iter()
                .map(|(&id, reservation)| (id, spec::Reservation::from(reservation)))
                .collect(),
            outcome: driver.outcome.clone(),
            now: driver.now,
            restocked: IgnoredAny,
        })
    }
}

impl Driver for InventoryDriver {
    type State = spec::Inventory;

    fn step(&mut self, step: &Step) -> Result {
        switch!(step {
            init => *self = Self::default(),
            doRestock(product: String, quantity) => {
                let result = self.inventory.restock(&product, quantity);
                self.record(result);
            },
            doReserve(user: String, product: String, quantity) => {
                let result = self.inventory.reserve(&UserId::restore(user), &product, quantity, self.now);
                self.record(result);
            },
            doConfirm(user: String, id) => {
                let result = self.inventory.confirm(&UserId::restore(user), id, self.now);
                self.record(result);
            },
            doCancel(user: String, id) => {
                let result = self.inventory.cancel(&UserId::restore(user), id, self.now);
                self.record(result);
            },
            doTick(seconds: u64) => self.now += seconds,
        })
    }
}

// 期限のちょうどの境界は、取り置き直後に TTL 進めて操作する手順でしか現れない。既定の 100 本では届かない回がある
#[quint_run(
    spec = "../../spec/inventory_test.qnt",
    main = "inventoryTest",
    max_samples = 400
)]
fn simulation() -> impl Driver {
    InventoryDriver::default()
}
