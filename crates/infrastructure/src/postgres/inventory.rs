use std::collections::BTreeMap;

use sqlx::{PgPool, Postgres, Transaction};

use super::unavailable;
use stock_reservation_domain::inventory::{Inventory, Reservation, Status};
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
        let tx = self.pool.begin().await.map_err(unavailable)?;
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

    /// 商品の行をロックしてから、在庫と取り置きを読む。同じ商品への操作はここで直列化され、別の商品とは並行に走る。
    /// 読み取りだけの操作もこれを使う。ロックなしでは在庫と取り置きを別の時点で読み、販売可能数がずれる。
    /// 取り置きはロックの後に読むこと。READ COMMITTED では、ロックを待った後の文から前の持ち主のコミットが見える。
    ///
    /// FOR UPDATE にすると、取り置きの外部キーの確認とも競合し、別の取り置きの書き込みまで待たせる。
    ///
    /// 時刻はロックの後に読む。ロック前の時刻や `now()` (トランザクション開始時刻) では、ロックを待つ間に期限が過ぎても
    /// 古い時刻のまま確定でき、期限切れとして他の人に渡った在庫を二重に使う。
    // shortcut: 商品の取り置きを毎回すべて読むので、件数に比例して遅くなる。取り置きが数万件を超えたら、
    // 販売可能数を集計クエリで求め、対象の取り置き 1 行だけを読む形に変える
    async fn lock(&mut self, product: &str) -> Result<LockedInventory, RepositoryError> {
        self.lock_with_next_id(product, 0).await
    }

    /// 取り置き用の `lock`。次の ID をシーケンスから取る。取り置きが拒否されても ID は戻らないので、ID は飛ぶことがある
    async fn lock_for_reserve(
        &mut self,
        product: &str,
    ) -> Result<LockedInventory, RepositoryError> {
        let (next_id,): (i64,) = sqlx::query_as("SELECT nextval('reservation_ids')")
            .fetch_one(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        self.lock_with_next_id(product, next_id as u64).await
    }

    /// 入荷の前に商品の行を作り、`lock` でロックできるようにする。
    /// 行がないまま初めての入荷が 2 つ重なると、どちらも在庫 0 を読んで書き、片方の入荷が消える。
    /// 入荷が拒否されたらトランザクションごと取り消すので、在庫 0 の行は残らない
    async fn ensure_product(&mut self, product: &str) -> Result<(), RepositoryError> {
        sqlx::query("INSERT INTO products (id, stock) VALUES ($1, 0) ON CONFLICT (id) DO NOTHING")
            .bind(product)
            .execute(&mut *self.tx)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    /// 取り置きの商品を引く。取り置きの商品は変わらないので、ロックの前に読んでよい
    async fn product_of(&mut self, id: u64) -> Result<Option<String>, RepositoryError> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT product FROM reservations WHERE id = $1")
                .bind(id as i64)
                .fetch_optional(&mut *self.tx)
                .await
                .map_err(unavailable)?;
        Ok(row.map(|(product,)| product))
    }

    /// 商品の在庫を書く。行は `lock` でロックした時点で必ずある。入荷では `ensure_product` が先に作る
    async fn save_stock(
        &mut self,
        inventory: &Inventory,
        product: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE products SET stock = $2 WHERE id = $1")
            .bind(product)
            .bind(inventory.stock_of(product) as i64)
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
        sqlx::query(
            "INSERT INTO reservations (id, owner, product, quantity, status, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id as i64)
        .bind(&reservation.owner)
        .bind(&reservation.product)
        .bind(reservation.quantity as i64)
        .bind(status_text(reservation.status))
        .bind(reservation.expires_at as i64)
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
        sqlx::query("UPDATE reservations SET status = $1 WHERE id = $2")
            .bind(status_text(reservation.status))
            .bind(id as i64)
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
        next_id: u64,
    ) -> Result<LockedInventory, RepositoryError> {
        let stock: Option<(i64,)> =
            sqlx::query_as("SELECT stock FROM products WHERE id = $1 FOR NO KEY UPDATE")
                .bind(product)
                .fetch_optional(&mut *self.tx)
                .await
                .map_err(unavailable)?;
        let stock = stock
            .map(|(stock,)| (product.to_owned(), stock as u64))
            .into_iter()
            .collect();

        // 行のロックを取った後の文で読む。上の SELECT の列に混ぜると、ロックを待つ前に評価されることがある
        let (now,): (i64,) = sqlx::query_as("SELECT extract(epoch FROM clock_timestamp())::bigint")
            .fetch_one(&mut *self.tx)
            .await
            .map_err(unavailable)?;

        let rows: Vec<(i64, String, String, i64, String, i64)> = sqlx::query_as(
            "SELECT id, owner, product, quantity, status, expires_at FROM reservations WHERE product = $1",
        )
        .bind(product)
        .fetch_all(&mut *self.tx)
        .await.map_err(unavailable)?;

        let reservations = rows
            .into_iter()
            .map(|(id, owner, product, quantity, status, expires_at)| {
                let status = status_from_text(&status).ok_or_else(|| {
                    sqlx::Error::Decode(format!("unknown reservation status: {status}").into())
                })?;
                Ok((
                    id as u64,
                    Reservation {
                        owner,
                        product,
                        quantity: quantity as u64,
                        status,
                        expires_at: expires_at as u64,
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, sqlx::Error>>()
            .map_err(unavailable)?;

        Ok(LockedInventory {
            inventory: Inventory::restore(stock, reservations, next_id),
            now: now as u64,
        })
    }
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
