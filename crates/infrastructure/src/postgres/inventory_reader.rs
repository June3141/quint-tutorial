use sqlx::{PgPool, Postgres, Transaction};

use super::inventory::{reservations_of, stock_entry};
use super::unavailable;
use stock_reservation_domain::inventory::Inventory;
use stock_reservation_services::ports::{InventoryReader, InventorySnapshot, RepositoryError};

/// 照会用の読み取り。ロックを取らず、REPEATABLE READ のスナップショットで読む
#[derive(Clone)]
pub struct PgInventoryReader {
    pool: PgPool,
}

impl PgInventoryReader {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// READ COMMITTED では文ごとに見える時点が変わり、在庫と取り置きの間に入った確定の分だけ販売可能数がずれる。
    /// REPEATABLE READ ならトランザクションの中の文はすべて最初の文の時点を見る
    async fn begin(&self) -> Result<Transaction<'static, Postgres>, RepositoryError> {
        self.pool
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .await
            .map_err(unavailable)
    }
}

impl InventoryReader for PgInventoryReader {
    async fn product(&self, product: &str) -> Result<InventorySnapshot, RepositoryError> {
        let mut tx = self.begin().await?;
        snapshot_of(&mut tx, product, None).await
    }

    async fn product_of_reservation(
        &self,
        id: u64,
    ) -> Result<Option<InventorySnapshot>, RepositoryError> {
        let mut tx = self.begin().await?;
        let product = sqlx::query_file_scalar!("sql/product_of_reservation.sql", id as i64)
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;

        match product {
            Some(product) => Ok(Some(snapshot_of(&mut tx, &product, Some(id)).await?)),
            None => Ok(None),
        }
    }
}

/// 読み取り専用のトランザクションなので、コミットせずに捨ててよい
async fn snapshot_of(
    tx: &mut Transaction<'static, Postgres>,
    product: &str,
    target: Option<u64>,
) -> Result<InventorySnapshot, RepositoryError> {
    let now = sqlx::query_file_scalar!("sql/current_time.sql")
        .fetch_one(&mut **tx)
        .await
        .map_err(unavailable)?;
    let stock = sqlx::query_file_scalar!("sql/product_stock.sql", product)
        .fetch_optional(&mut **tx)
        .await
        .map_err(unavailable)?;
    let reservations = reservations_of(tx, product, now, target).await?;

    Ok(InventorySnapshot {
        inventory: Inventory::restore(stock_entry(product, stock), reservations, 0),
        now: now as u64,
    })
}
