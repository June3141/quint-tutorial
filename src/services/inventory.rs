use sqlx::PgPool;

use super::ServiceError;
use super::users::require_admin;
use crate::domain::inventory::{InventoryError, Reservation, Status};
use crate::domain::user::User;
use crate::infrastructure::repositories::{InventoryRepository, LockedInventory};

/// まとめての取り置きで、1 回に書ける商品の数。超えると 1 つのリクエストが多数の行のロックを長く持ち、他の取り置きを止められる
pub const MAX_BATCH_ITEMS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductStock {
    pub stock: u64,
    pub available: u64,
}

#[derive(Debug, Clone)]
pub struct ReservationRequest {
    pub product: String,
    pub quantity: u64,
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

#[derive(Clone)]
pub struct InventoryService {
    pool: PgPool,
}

impl InventoryService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// 入荷したことのない商品も在庫 0 として返す。spec が在庫のない商品を在庫 0 と扱うのに合わせる
    pub async fn product(&self, product: &str) -> Result<ProductStock, ServiceError> {
        let mut tx = self.pool.begin().await?;
        let locked = InventoryRepository::new(&mut tx).lock(product).await?;

        Ok(ProductStock {
            stock: locked.inventory.stock_of(product),
            available: locked.inventory.available(product, locked.now),
        })
    }

    pub async fn restock(
        &self,
        actor: &User,
        product: &str,
        quantity: u64,
    ) -> Result<(), ServiceError> {
        require_admin(actor)?;

        let mut tx = self.pool.begin().await?;
        let mut repo = InventoryRepository::new(&mut tx);
        repo.ensure_product(product).await?;
        let mut locked = repo.lock(product).await?;

        locked.inventory.restock(product, quantity)?;

        repo.save_stock(&locked.inventory, product).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn reserve(
        &self,
        actor: &User,
        request: &ReservationRequest,
    ) -> Result<u64, ServiceError> {
        let mut tx = self.pool.begin().await?;
        let id = reserve_in(&mut InventoryRepository::new(&mut tx), actor, request).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// 1 つのトランザクションで順に取り置く。どれかが拒否されたら、コミットせずに全部取り消す
    pub async fn reserve_batch(
        &self,
        actor: &User,
        requests: &[ReservationRequest],
    ) -> Result<Vec<u64>, ServiceError> {
        if requests.is_empty() {
            return Err(InventoryError::InvalidQuantity.into());
        }
        if requests.len() > MAX_BATCH_ITEMS {
            return Err(ServiceError::TooManyItems {
                max: MAX_BATCH_ITEMS,
            });
        }

        let mut tx = self.pool.begin().await?;
        let mut repo = InventoryRepository::new(&mut tx);
        // spec/lock_order.qnt のとおり、商品の名前の順に先にロックを取る。
        // 書かれた順に取ると、逆の順番で書いたリクエストと互いのロックを待ってデッドロックする
        let mut products: Vec<&str> = requests.iter().map(|r| r.product.as_str()).collect();
        products.sort_unstable();
        products.dedup();
        for product in products {
            repo.lock(product).await?;
        }

        let mut ids = Vec::with_capacity(requests.len());
        for request in requests {
            ids.push(reserve_in(&mut repo, actor, request).await?);
        }
        tx.commit().await?;
        Ok(ids)
    }

    pub async fn reservation(
        &self,
        actor: &User,
        id: u64,
    ) -> Result<ReservationView, ServiceError> {
        let mut tx = self.pool.begin().await?;
        let locked = lock_reservation_product(&mut InventoryRepository::new(&mut tx), id).await?;

        let reservation = locked.inventory.reservation(actor.id.as_str(), id)?;
        Ok(ReservationView {
            id,
            product: reservation.product.clone(),
            quantity: reservation.quantity,
            state: ReservationState::of(reservation, locked.now),
        })
    }

    pub async fn confirm(&self, actor: &User, id: u64) -> Result<(), ServiceError> {
        let mut tx = self.pool.begin().await?;
        let mut repo = InventoryRepository::new(&mut tx);
        let mut locked = lock_reservation_product(&mut repo, id).await?;

        locked
            .inventory
            .confirm(actor.id.as_str(), id, locked.now)?;

        let product = &locked.inventory.reservations()[&id].product;
        repo.save_stock(&locked.inventory, product).await?;
        repo.update_reservation_status(&locked.inventory, id)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn cancel(&self, actor: &User, id: u64) -> Result<(), ServiceError> {
        let mut tx = self.pool.begin().await?;
        let mut repo = InventoryRepository::new(&mut tx);
        let mut locked = lock_reservation_product(&mut repo, id).await?;

        locked.inventory.cancel(actor.id.as_str(), id, locked.now)?;

        repo.update_reservation_status(&locked.inventory, id)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn reserve_in(
    repo: &mut InventoryRepository<'_>,
    actor: &User,
    request: &ReservationRequest,
) -> Result<u64, ServiceError> {
    let mut locked = repo.lock_for_reserve(&request.product).await?;
    let id = locked.inventory.reserve(
        actor.id.as_str(),
        &request.product,
        request.quantity,
        locked.now,
    )?;
    repo.insert_reservation(&locked.inventory, id).await?;
    Ok(id)
}

/// 取り置きの商品の行をロックして読む。取り置きがなければ、持ち主の確認と同じ NotFound を返す
async fn lock_reservation_product(
    repo: &mut InventoryRepository<'_>,
    id: u64,
) -> Result<LockedInventory, ServiceError> {
    let product = repo
        .product_of(id)
        .await?
        .ok_or(InventoryError::NotFound { id })?;
    Ok(repo.lock(&product).await?)
}
