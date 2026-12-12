mod spec;

use quint_connect::{Driver, Result, State, Step, quint_run, switch};
use stock_reservation_api::domain::inventory::{Inventory, InventoryError, Reservation, Status};

#[derive(Default)]
struct InventoryDriver {
    inventory: Inventory,
    // 直前の操作の結果。戻り値を捨てると、状態を変えない拒否どうし (NotFound と NotReserved など) を区別できない
    outcome: spec::Outcome,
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
            owner: reservation.owner.clone(),
            product: reservation.product.clone(),
            quantity: reservation.quantity,
            status: spec::Status::from(reservation.status),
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
                let result = self.inventory.reserve(&user, &product, quantity);
                self.record(result);
            },
            doConfirm(user: String, id) => {
                let result = self.inventory.confirm(&user, id);
                self.record(result);
            },
            doCancel(user: String, id) => {
                let result = self.inventory.cancel(&user, id);
                self.record(result);
            },
        })
    }
}

#[quint_run(spec = "spec/inventory_test.qnt", main = "inventoryTest")]
fn simulation() -> impl Driver {
    InventoryDriver::default()
}
