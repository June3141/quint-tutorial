use crate::ServiceError;
use crate::ports::InventoryReader;

/// 一覧で 1 回に返す件数の上限と既定値。上限がないと、1 つのリクエストで持ち主の取り置きを全件読ませられる
pub const MAX_PAGE_SIZE: usize = 100;
pub const DEFAULT_PAGE_SIZE: usize = 50;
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

impl ReservationView {
    fn of(id: u64, reservation: &Reservation, now: u64) -> Self {
        Self {
            id,
            product: reservation.product.clone(),
            quantity: reservation.quantity,
            state: ReservationState::of(reservation, now),
        }
    }
}

/// 一覧の 1 ページ。`next` があれば、それを `after` に渡すと続きを読める
#[derive(Debug, Clone)]
pub struct ReservationPage {
    pub items: Vec<ReservationView>,
    pub next: Option<u64>,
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
        super::check_product(product)?;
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
        Ok(ReservationView::of(id, reservation, snapshot.now))
    }

    /// 自分の取り置きを ID の順に返す。ID で区切るので、ページをめくる間に取り置きが増えても重複は出ない。
    /// ID はロックの前に採番するので、コミットの順は ID の順と限らず、めくる間にできた取り置きは出ないことがある
    pub async fn reservations(
        &self,
        actor: &User,
        after: Option<u64>,
        limit: Option<usize>,
    ) -> Result<ReservationPage, ServiceError> {
        let limit = limit.unwrap_or(DEFAULT_PAGE_SIZE);
        if !(1..=MAX_PAGE_SIZE).contains(&limit) {
            return Err(ServiceError::InvalidPageSize { max: MAX_PAGE_SIZE });
        }

        // 1 件多く読み、続きがあるかを知る
        let read = self
            .reader
            .reservations_of_owner(&actor.id, after, limit + 1)
            .await?;
        let more = read.reservations.len() > limit;
        let items: Vec<ReservationView> = read
            .reservations
            .iter()
            .take(limit)
            .map(|(id, reservation)| ReservationView::of(*id, reservation, read.now))
            .collect();
        let next = if more {
            items.last().map(|item| item.id)
        } else {
            None
        };

        Ok(ReservationPage { items, next })
    }
}
