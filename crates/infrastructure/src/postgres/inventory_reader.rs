use sqlx::{PgPool, Postgres, Transaction};

use super::inventory::{ReservationRow, reservations_of, stock_entry};
use super::unavailable;
use stock_reservation_domain::inventory::Inventory;
use stock_reservation_domain::user::UserId;
use stock_reservation_services::ports::{
    InventoryReader, InventorySnapshot, OwnerReservations, RepositoryError,
};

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
    /// 期限の判定に使う時刻を、スナップショットを決める最初の文で読む (spec/concurrency/reader_clock.qnt)。
    /// 後の文で読むと、スナップショットに見えない確定の後の時刻で判定し、確定した取り置きを期限切れと答えうる
    async fn begin(&self) -> Result<(Transaction<'static, Postgres>, i64), RepositoryError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .await
            .map_err(unavailable)?;
        let now = sqlx::query_file_scalar!("sql/current_time.sql")
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        Ok((tx, now))
    }
}

impl InventoryReader for PgInventoryReader {
    async fn product(&self, product: &str) -> Result<InventorySnapshot, RepositoryError> {
        let (mut tx, now) = self.begin().await?;
        snapshot_of(&mut tx, now, product, None).await
    }

    async fn product_of_reservation(
        &self,
        id: u64,
    ) -> Result<Option<InventorySnapshot>, RepositoryError> {
        let (mut tx, now) = self.begin().await?;
        let product = sqlx::query_file_scalar!("sql/product_of_reservation.sql", id as i64)
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;

        match product {
            Some(product) => Ok(Some(snapshot_of(&mut tx, now, &product, Some(id)).await?)),
            None => Ok(None),
        }
    }

    async fn reservations_of_owner(
        &self,
        owner: &UserId,
        after: Option<u64>,
        limit: usize,
    ) -> Result<OwnerReservations, RepositoryError> {
        // ID は BIGINT に収まるので、それより大きい after の後ろには何もない。
        // `as` で変換すると負になり、先頭から読んでしまう
        let Ok(after) = after.map(i64::try_from).transpose() else {
            return Ok(OwnerReservations {
                reservations: Vec::new(),
                now: 0,
            });
        };
        let (mut tx, now) = self.begin().await?;
        let reservations = sqlx::query_file_as!(
            ReservationRow,
            "sql/reservations_of_owner.sql",
            owner.as_str(),
            after,
            limit as i64
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?
        .into_iter()
        .map(ReservationRow::into_reservation)
        .collect::<Result<_, _>>()?;

        Ok(OwnerReservations {
            reservations,
            now: now as u64,
        })
    }
}

/// 読み取り専用のトランザクションなので、コミットせずに捨ててよい
async fn snapshot_of(
    tx: &mut Transaction<'static, Postgres>,
    now: i64,
    product: &str,
    target: Option<u64>,
) -> Result<InventorySnapshot, RepositoryError> {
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
