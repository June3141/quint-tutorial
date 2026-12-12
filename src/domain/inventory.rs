mod error;
mod reservation;

use std::collections::BTreeMap;

pub use error::InventoryError;
pub use reservation::{Reservation, Status};

// 在庫は PostgreSQL の BIGINT (i64) に保存するので、u64 の全域は使えない
pub const MAX_STOCK: u64 = i64::MAX as u64;

#[derive(Debug)]
pub struct Inventory {
    // 入荷に成功した商品だけがキーを持つ。キーのない商品の在庫は 0。spec の stock と同じ形にして MBT で比べる
    stock: BTreeMap<String, u64>,
    reservations: BTreeMap<u64, Reservation>,
    next_id: u64,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            stock: BTreeMap::new(),
            reservations: BTreeMap::new(),
            next_id: 0,
        }
    }

    /// 保存済みの状態から組み立てる。不変条件は検査せず、保存前にドメインを通った値であることに頼る
    pub fn restore(
        stock: BTreeMap<String, u64>,
        reservations: BTreeMap<u64, Reservation>,
        next_id: u64,
    ) -> Self {
        Self {
            stock,
            reservations,
            next_id,
        }
    }

    pub fn stock(&self) -> &BTreeMap<String, u64> {
        &self.stock
    }

    pub fn stock_of(&self, product: &str) -> u64 {
        self.stock.get(product).copied().unwrap_or(0)
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn reservations(&self) -> &BTreeMap<u64, Reservation> {
        &self.reservations
    }

    pub fn available(&self, product: &str) -> u64 {
        let reserved: u64 = self
            .reservations
            .values()
            .filter(|reservation| {
                reservation.product == product && reservation.status == Status::Reserved
            })
            .map(|reservation| reservation.quantity)
            .sum();

        self.stock_of(product) - reserved
    }

    pub fn restock(&mut self, product: &str, quantity: u64) -> Result<(), InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }

        let stock = self.stock_of(product);
        let restocked = stock
            .checked_add(quantity)
            .filter(|&stock| stock <= MAX_STOCK)
            .ok_or(InventoryError::StockLimitExceeded {
                stock,
                requested: quantity,
            })?;
        self.stock.insert(product.to_owned(), restocked);
        Ok(())
    }

    pub fn reserve(
        &mut self,
        user: &str,
        product: &str,
        quantity: u64,
    ) -> Result<u64, InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }

        let available = self.available(product);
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
                owner: user.to_owned(),
                product: product.to_owned(),
                quantity,
                status: Status::Reserved,
            },
        );
        self.next_id += 1;

        Ok(id)
    }

    /// 持ち主以外には、存在しない ID と同じく NotFound を返す。ID の存在も状態も教えない
    pub fn reservation(&self, user: &str, id: u64) -> Result<&Reservation, InventoryError> {
        self.reservations
            .get(&id)
            .filter(|reservation| reservation.owner == user)
            .ok_or(InventoryError::NotFound { id })
    }

    fn reservation_mut(&mut self, user: &str, id: u64) -> Result<&mut Reservation, InventoryError> {
        self.reservations
            .get_mut(&id)
            .filter(|reservation| reservation.owner == user)
            .ok_or(InventoryError::NotFound { id })
    }

    pub fn confirm(&mut self, user: &str, id: u64) -> Result<(), InventoryError> {
        let reservation = self.reservation_mut(user, id)?;

        if reservation.status != Status::Reserved {
            return Err(InventoryError::NotReserved {
                id,
                status: reservation.status,
            });
        }

        reservation.status = Status::Confirmed;
        let quantity = reservation.quantity;
        let product = reservation.product.clone();
        // 取り置きは販売可能数の範囲でしか作れないので、取り置いた商品は必ず在庫のキーを持つ
        *self
            .stock
            .get_mut(&product)
            .expect("reserved product has stock") -= quantity;

        Ok(())
    }

    pub fn cancel(&mut self, user: &str, id: u64) -> Result<(), InventoryError> {
        let reservation = self.reservation_mut(user, id)?;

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
