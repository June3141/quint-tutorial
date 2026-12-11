mod error;
mod reservation;

use std::collections::BTreeMap;

pub use error::InventoryError;
pub use reservation::{Reservation, Status};

// 在庫は PostgreSQL の BIGINT (i64) に保存するので、u64 の全域は使えない
pub const MAX_STOCK: u64 = i64::MAX as u64;

#[derive(Debug)]
pub struct Inventory {
    stock: u64,
    reservations: BTreeMap<u64, Reservation>,
    next_id: u64,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            stock: 0,
            reservations: BTreeMap::new(),
            next_id: 0,
        }
    }

    /// 保存済みの状態から組み立てる。不変条件は検査せず、保存前にドメインを通った値であることに頼る
    pub fn restore(stock: u64, reservations: BTreeMap<u64, Reservation>, next_id: u64) -> Self {
        Self {
            stock,
            reservations,
            next_id,
        }
    }

    pub fn stock(&self) -> u64 {
        self.stock
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn reservations(&self) -> &BTreeMap<u64, Reservation> {
        &self.reservations
    }

    pub fn available(&self) -> u64 {
        let reserved: u64 = self
            .reservations
            .values()
            .filter(|reservation| reservation.status == Status::Reserved)
            .map(|reservation| reservation.quantity)
            .sum();

        self.stock - reserved
    }

    pub fn restock(&mut self, quantity: u64) -> Result<(), InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }

        self.stock = self
            .stock
            .checked_add(quantity)
            .filter(|&stock| stock <= MAX_STOCK)
            .ok_or(InventoryError::StockLimitExceeded {
                stock: self.stock,
                requested: quantity,
            })?;
        Ok(())
    }

    pub fn reserve(&mut self, quantity: u64) -> Result<u64, InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }

        let available = self.available();
        let id = self.next_id;

        if quantity > available {
            return Err(InventoryError::AvailableShortage {
                requested: quantity,
                available,
            });
        }

        self.reservations.insert(
            id,
            Reservation {
                quantity,
                status: Status::Reserved,
            },
        );
        self.next_id += 1;

        Ok(id)
    }

    pub fn confirm(&mut self, id: u64) -> Result<(), InventoryError> {
        let reservation = self
            .reservations
            .get_mut(&id)
            .ok_or(InventoryError::NotFound { id })?;

        if reservation.status != Status::Reserved {
            return Err(InventoryError::NotReserved {
                id,
                status: reservation.status,
            });
        }

        reservation.status = Status::Confirmed;
        self.stock -= reservation.quantity;

        Ok(())
    }

    pub fn cancel(&mut self, id: u64) -> Result<(), InventoryError> {
        let reservation = self
            .reservations
            .get_mut(&id)
            .ok_or(InventoryError::NotFound { id })?;

        if reservation.status != Status::Reserved {
            return Err(InventoryError::NotReserved {
                id,
                status: reservation.status,
            });
        }

        reservation.status = Status::Cancelled;
        Ok(())
    }
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}
