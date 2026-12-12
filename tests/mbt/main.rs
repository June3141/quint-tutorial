mod spec;

use quint_connect::{Driver, Result, State, Step, quint_run, switch};
use stock_reservation_api::domain::inventory::{Inventory, Reservation, Status};

#[derive(Default)]
struct InventoryDriver {
    inventory: Inventory,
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
            quantity: reservation.quantity,
            status: spec::Status::from(reservation.status),
        }
    }
}

impl State<InventoryDriver> for spec::Inventory {
    fn from_driver(driver: &InventoryDriver) -> Result<Self> {
        let inventory = &driver.inventory;

        Ok(Self {
            stock: inventory.stock(),
            next_id: inventory.next_id(),
            reservations: inventory
                .reservations()
                .iter()
                .map(|(&id, reservation)| (id, spec::Reservation::from(reservation)))
                .collect(),
        })
    }
}

impl Driver for InventoryDriver {
    type State = spec::Inventory;

    fn step(&mut self, step: &Step) -> Result {
        switch!(step {
            init => self.inventory = Inventory::new(),
            doRestock(quantity) => {let _ = self.inventory.restock(quantity); },
            doReserve(user: String, quantity) => {let _ = self.inventory.reserve(&user, quantity); },
            doConfirm(user: String, id) => {let _ = self.inventory.confirm(&user, id); },
            doCancel(user: String, id) => {let _ = self.inventory.cancel(&user, id); },
        })
    }
}

#[quint_run(spec = "spec/inventory_test.qnt", main = "inventoryTest")]
fn simulation() -> impl Driver {
    InventoryDriver::default()
}
