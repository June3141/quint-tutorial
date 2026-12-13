use crate::ServiceError;
use crate::ports::InventoryReader;
use stock_reservation_domain::inventory::{InventoryError, Reservation, Status};
use stock_reservation_domain::user::User;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductStock {
    pub stock: u64,
    pub available: u64,
}

/// 照会した時刻での取り置きの見え方。期限切れはドメインの状態ではなく、時刻で決まる
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservationState {
    Reserved,
    Confirmed,
    Cancelled,
    Expired,
}

impl ReservationState {
    fn of(reservation: &Reservation, now: u64) -> Self {
        match reservation.status {
            Status::Reserved if !reservation.is_active(now) => Self::Expired,
            Status::Reserved => Self::Reserved,
            Status::Confirmed => Self::Confirmed,
            Status::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReservationView {
    pub id: u64,
    pub product: String,
    pub quantity: u64,
    pub state: ReservationState,
}

/// 在庫の照会。読んだデータから見え方を作るのはドメインに任せ、販売可能数や期限の計算を SQL に持たない。
/// SQL に持つと、MBT が検査するドメインの計算と二重になり、ずれても気づけない
#[derive(Clone)]
pub struct InventoryQueries<R> {
    reader: R,
}

impl<R: InventoryReader> InventoryQueries<R> {
    pub fn new(reader: R) -> Self {
        Self { reader }
    }

    /// 入荷したことのない商品も在庫 0 として返す。spec が在庫のない商品を在庫 0 と扱うのに合わせる
    pub async fn product(&self, product: &str) -> Result<ProductStock, ServiceError> {
        let snapshot = self.reader.product(product).await?;

        Ok(ProductStock {
            stock: snapshot.inventory.stock_of(product),
            available: snapshot.inventory.available(product, snapshot.now),
        })
    }

    /// 持ち主以外には、取り置きがないときと同じ NotFound を返す
    pub async fn reservation(
        &self,
        actor: &User,
        id: u64,
    ) -> Result<ReservationView, ServiceError> {
        let snapshot = self
            .reader
            .product_of_reservation(id)
            .await?
            .ok_or(InventoryError::NotFound { id })?;

        let reservation = snapshot.inventory.reservation(&actor.id, id)?;
        Ok(ReservationView {
            id,
            product: reservation.product.clone(),
            quantity: reservation.quantity,
            state: ReservationState::of(reservation, snapshot.now),
        })
    }
}
