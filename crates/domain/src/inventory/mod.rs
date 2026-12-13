mod error;
mod reservation;

use std::collections::BTreeMap;

pub use error::InventoryError;
pub use reservation::{Reservation, Status};

use crate::user::UserId;

// 在庫は PostgreSQL の BIGINT (i64) に保存するので、u64 の全域は使えない
pub const MAX_STOCK: u64 = i64::MAX as u64;

/// 取り置きの有効期間 (秒)。spec の TTL と同じ値にして、MBT で期限の境界を比べる
pub const RESERVATION_TTL: u64 = 900;

#[derive(Debug, Default)]
pub struct Inventory {
    // 入荷に成功した商品だけがキーを持つ。キーのない商品の在庫は 0。spec の stock と同じ形にして MBT で比べる
    stock: BTreeMap<String, u64>,
    reservations: BTreeMap<u64, Reservation>,
    next_id: u64,
}

impl Inventory {
    /// 保存済みの状態から組み立てる。不変条件は検査せず、保存前にドメインを通った値であることに頼る。
    /// 取り置きは、期限内のものと、これから照会・確定・取り消しする取り置きを含んでいればよい。
    /// それ以外の取り置きは販売可能数にも判定にも効かないので、省いて組み立ててよい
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

    /// 期限切れの取り置きは数えない。誰も操作しなくても、期限が来れば販売可能数に戻る
    pub fn available(&self, product: &str, now: u64) -> u64 {
        let reserved: u64 = self
            .reservations
            .values()
            .filter(|reservation| reservation.product == product && reservation.is_active(now))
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
        user: &UserId,
        product: &str,
        quantity: u64,
        now: u64,
    ) -> Result<u64, InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }

        let available = self.available(product, now);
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
                owner: user.clone(),
                product: product.to_owned(),
                quantity,
                status: Status::Reserved,
                expires_at: now + RESERVATION_TTL,
            },
        );
        self.next_id += 1;

        Ok(id)
    }

    /// 持ち主以外には、存在しない ID と同じく NotFound を返す。ID の存在も状態も教えない
    pub fn reservation(&self, user: &UserId, id: u64) -> Result<&Reservation, InventoryError> {
        self.reservations
            .get(&id)
            .filter(|reservation| &reservation.owner == user)
            .ok_or(InventoryError::NotFound { id })
    }

    /// 確定・取り消しの対象を引く。確認の順番は持ち主、状態、期限で、spec の outcome と合わせる。
    /// 持ち主を後に回すと、他人の取り置きの状態や期限を NotReserved や Expired で漏らす
    fn reserved_mut(
        &mut self,
        user: &UserId,
        id: u64,
        now: u64,
    ) -> Result<&mut Reservation, InventoryError> {
        let reservation = self
            .reservations
            .get_mut(&id)
            .filter(|reservation| &reservation.owner == user)
            .ok_or(InventoryError::NotFound { id })?;

        if reservation.status != Status::Reserved {
            return Err(InventoryError::NotReserved {
                id,
                status: reservation.status,
            });
        }
        if now >= reservation.expires_at {
            return Err(InventoryError::Expired { id });
        }

        Ok(reservation)
    }

    pub fn confirm(&mut self, user: &UserId, id: u64, now: u64) -> Result<(), InventoryError> {
        let reservation = self.reserved_mut(user, id, now)?;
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

    pub fn cancel(&mut self, user: &UserId, id: u64, now: u64) -> Result<(), InventoryError> {
        let reservation = self.reserved_mut(user, id, now)?;
        reservation.status = Status::Cancelled;
        Ok(())
    }
}
