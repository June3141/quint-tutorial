use std::collections::BTreeMap;

use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use super::{set_lock_timeout, unavailable};
use stock_reservation_domain::inventory::{Inventory, Reservation, Status};
use stock_reservation_domain::user::UserId;
use stock_reservation_services::ports::{
    InventoryTx, InventoryUnitOfWork, LockedInventory, RepositoryError,
};

// u64 と BIGINT の変換は `as` で済ませる。ドメインが在庫を i64::MAX 以下に抑え、
// 変換で負の値になっても CHECK 制約が書き込みを拒むので、壊れた値は保存されない。

#[derive(Clone)]
pub struct PgInventoryUnitOfWork {
    pool: PgPool,
}

impl PgInventoryUnitOfWork {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl InventoryUnitOfWork for PgInventoryUnitOfWork {
    type Tx = PgInventoryTx;

    async fn begin(&self) -> Result<PgInventoryTx, RepositoryError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        set_lock_timeout(&mut tx).await?;
        Ok(PgInventoryTx { tx })
    }
}

pub struct PgInventoryTx {
    tx: Transaction<'static, Postgres>,
}

impl InventoryTx for PgInventoryTx {
    async fn commit(self) -> Result<(), RepositoryError> {
        self.tx.commit().await.map_err(unavailable)
    }

    async fn lock_owner(&mut self, owner: &UserId) -> Result<bool, RepositoryError> {
        sqlx::query_file_scalar!("sql/lock_owner.sql", owner.as_str())
            .fetch_one(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        sqlx::query_file_scalar!("sql/owner_is_active.sql", owner.as_str())
            .fetch_one(&mut *self.tx)
            .await
            .map_err(unavailable)
    }

    /// 商品の行をロックしてから、在庫と取り置きを読む。同じ商品への操作はここで直列化され、別の商品とは並行に走る。
    /// 取り置きはロックの後に読むこと。READ COMMITTED では、ロックを待った後の文から前の持ち主のコミットが見える。
    ///
    /// FOR UPDATE にすると、取り置きの外部キーの確認とも競合し、別の取り置きの書き込みまで待たせる。
    ///
    /// 時刻はロックの後に読む。ロック前の時刻や `now()` (トランザクション開始時刻) では、ロックを待つ間に期限が過ぎても
    /// 古い時刻のまま確定でき、期限切れとして他の人に渡った在庫を二重に使う。
    // shortcut: 期限内の取り置きは毎回すべて読むので、同じ商品の取り置き中の件数に比例して遅くなる。
    // 1 商品で数万件が同時に取り置き中になるなら、販売可能数を集計クエリで求める形に変える
    async fn lock(
        &mut self,
        product: &str,
        target: Option<u64>,
    ) -> Result<LockedInventory, RepositoryError> {
        self.lock_with_next_id(product, target, 0).await
    }

    async fn acquire(&mut self, product: &str) -> Result<bool, RepositoryError> {
        let stock = sqlx::query_file_scalar!("sql/lock_product.sql", product)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        Ok(stock.is_some())
    }

    /// 取り置き用の `lock`。次の ID をシーケンスから取る。取り置きが拒否されても ID は戻らないので、ID は飛ぶことがある
    async fn lock_for_reserve(
        &mut self,
        product: &str,
    ) -> Result<LockedInventory, RepositoryError> {
        let next_id = sqlx::query_file_scalar!("sql/next_reservation_id.sql")
            .fetch_one(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        self.lock_with_next_id(product, None, next_id as u64).await
    }

    /// 入荷の前に商品の行を作り、`lock` でロックできるようにする。
    /// 行がないまま初めての入荷が 2 つ重なると、どちらも在庫 0 を読んで書き、片方の入荷が消える。
    /// 入荷が拒否されたらトランザクションごと取り消すので、在庫 0 の行は残らない
    async fn ensure_product(&mut self, product: &str) -> Result<(), RepositoryError> {
        sqlx::query_file!("sql/ensure_product.sql", product)
            .execute(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    /// 取り置きの商品を引く。取り置きの商品は変わらないので、ロックの前に読んでよい
    async fn product_of(&mut self, id: u64) -> Result<Option<String>, RepositoryError> {
        sqlx::query_file_scalar!("sql/product_of_reservation.sql", id as i64)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(unavailable)
    }

    /// 商品の在庫を書く。行は `lock` でロックした時点で必ずある。入荷では `ensure_product` が先に作る
    async fn save_stock(
        &mut self,
        inventory: &Inventory,
        product: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query_file!(
            "sql/save_stock.sql",
            product,
            inventory.stock_of(product) as i64
        )
        .execute(&mut *self.tx)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    /// 新しい取り置きを保存する。ID が使用済みなら主キーの重複で失敗させ、既存の取り置きを上書きしない
    async fn insert_reservation(
        &mut self,
        inventory: &Inventory,
        id: u64,
    ) -> Result<(), RepositoryError> {
        let reservation = &inventory.reservations()[&id];
        sqlx::query_file!(
            "sql/insert_reservation.sql",
            id as i64,
            reservation.owner.as_str(),
            reservation.product,
            reservation.quantity as i64,
            status_text(reservation.status),
            reservation.expires_at as i64
        )
        .execute(&mut *self.tx)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    /// 確定・取り消しで変わるのは状態だけなので、持ち主と数量は書き換えない
    async fn update_reservation_status(
        &mut self,
        inventory: &Inventory,
        id: u64,
    ) -> Result<(), RepositoryError> {
        let reservation = &inventory.reservations()[&id];
        sqlx::query_file!(
            "sql/update_reservation_status.sql",
            status_text(reservation.status),
            id as i64
        )
        .execute(&mut *self.tx)
        .await
        .map_err(unavailable)?;
        Ok(())
    }
}

impl PgInventoryTx {
    async fn lock_with_next_id(
        &mut self,
        product: &str,
        target: Option<u64>,
        next_id: u64,
    ) -> Result<LockedInventory, RepositoryError> {
        let stock = sqlx::query_file_scalar!("sql/lock_product.sql", product)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        let stock = stock_entry(product, stock);

        // 行のロックを取った後の文で読む。上の SELECT の列に混ぜると、ロックを待つ前に評価されることがある
        let now = sqlx::query_file_scalar!("sql/current_time.sql")
            .fetch_one(&mut *self.tx)
            .await
            .map_err(unavailable)?;

        let reservations = reservations_of(&mut self.tx, product, now, target).await?;

        Ok(LockedInventory {
            inventory: Inventory::restore(stock, reservations, next_id),
            now: now as u64,
        })
    }
}

pub(super) fn stock_entry(product: &str, stock: Option<i64>) -> BTreeMap<String, u64> {
    stock
        .map(|stock| (product.to_owned(), stock as u64))
        .into_iter()
        .collect()
}

/// 取り置きの行。取り置きを読む SQL はすべてこの列を同じ名前で返す
pub(super) struct ReservationRow {
    pub(super) id: i64,
    pub(super) owner: String,
    pub(super) product: String,
    pub(super) quantity: i64,
    pub(super) status: String,
    pub(super) expires_at: i64,
}

impl ReservationRow {
    pub(super) fn into_reservation(self) -> Result<(u64, Reservation), RepositoryError> {
        let status = status_from_text(&self.status).ok_or_else(|| {
            unavailable(sqlx::Error::Decode(
                format!("unknown reservation status: {}", self.status).into(),
            ))
        })?;
        Ok((
            self.id as u64,
            Reservation {
                owner: UserId::restore(self.owner),
                product: self.product,
                quantity: self.quantity as u64,
                status,
                expires_at: self.expires_at as u64,
            },
        ))
    }
}

pub(super) async fn reservations_of(
    conn: &mut PgConnection,
    product: &str,
    now: i64,
    target: Option<u64>,
) -> Result<BTreeMap<u64, Reservation>, RepositoryError> {
    sqlx::query_file_as!(
        ReservationRow,
        "sql/reservations_of_product.sql",
        product,
        now,
        target.map(|id| id as i64)
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(unavailable)?
    .into_iter()
    .map(ReservationRow::into_reservation)
    .collect()
}

// 読み書きの対応はこの 2 つで閉じる。綴りを変えるときは両方と、既存の行のマイグレーションをそろえる
fn status_text(status: Status) -> &'static str {
    match status {
        Status::Reserved => "reserved",
        Status::Confirmed => "confirmed",
        Status::Cancelled => "cancelled",
    }
}

fn status_from_text(text: &str) -> Option<Status> {
    match text {
        "reserved" => Some(Status::Reserved),
        "confirmed" => Some(Status::Confirmed),
        "cancelled" => Some(Status::Cancelled),
        _ => None,
    }
}
