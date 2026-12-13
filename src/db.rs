use std::collections::BTreeMap;

use sqlx::{PgConnection, PgPool};

use crate::domain::inventory::{Inventory, Reservation, Status};

// u64 と BIGINT の変換は `as` で済ませる。ドメインが在庫を i64::MAX 以下に抑え、
// 変換で負の値になっても CHECK 制約が書き込みを拒むので、壊れた値は保存されない。

/// 商品の行を FOR NO KEY UPDATE でロックしてから、その商品の在庫と取り置きを読む。トランザクションの中で呼ぶこと。
/// 行ロックが同じ商品への書き込みどうしを直列化するので、読んで書き戻す間に他の更新が割り込まない。
/// 別の商品への操作はロックを取り合わず、並行に走る。
///
/// 読み取りだけの API もこれを使う。ロックを取らずに読むと、在庫数と取り置きを別々の時点で読み、
/// その間にコミットされた確定の分だけ販売可能数がずれる。
/// 取り置きは商品の行をロックした後に読むこと。分離レベルは PostgreSQL 既定の READ COMMITTED を前提とし、
/// ロックを待った後の文は、直前にロックを持っていたトランザクションのコミットまで見える。
///
/// 入荷したことのない商品には行がなく、ロックも取れない。取り置きは販売可能数 0 で拒否されるので問題ないが、
/// 入荷は先に `ensure_product` で行を作ってからこれを呼ぶこと。
///
/// FOR UPDATE ではなく FOR NO KEY UPDATE にする。FOR UPDATE は取り置きの外部キーの確認とも競合し、
/// 別のトランザクションがこの商品を参照する取り置きを書くのまで待たせる。
///
/// 戻り値の次の取り置き ID は 0 で、取り置きを作らない操作用。取り置きには `load_for_reserve` を使う。
///
/// 一緒に返す現在の時刻は、ロックを取った後に DB の時計で読む。期限の判定はすべてこの時刻で行うこと。
/// ロックの前に読んだ時刻を使うと、ロックを待つ間に期限が過ぎ、別の取り置きが期限切れとして在庫を使った後で、
/// 古い時刻のまま確定できてしまう。`now()` はトランザクションの開始時刻なので、同じ理由で使えない
// shortcut: 商品の取り置きを毎回すべて読むので、件数に比例して遅くなる。取り置きが数万件を超えたら、
// 販売可能数を集計クエリで求め、対象の取り置き 1 行だけを読む形に変える
pub async fn load(conn: &mut PgConnection, product: &str) -> Result<(Inventory, u64), sqlx::Error> {
    load_with_next_id(conn, product, 0).await
}

/// 取り置き用の `load`。次の ID をシーケンスから取る。取り置きが拒否されても ID は戻らないので、ID は飛ぶことがある
pub async fn load_for_reserve(
    conn: &mut PgConnection,
    product: &str,
) -> Result<(Inventory, u64), sqlx::Error> {
    let (next_id,): (i64,) = sqlx::query_as("SELECT nextval('reservation_ids')")
        .fetch_one(&mut *conn)
        .await?;
    load_with_next_id(conn, product, next_id as u64).await
}

async fn load_with_next_id(
    conn: &mut PgConnection,
    product: &str,
    next_id: u64,
) -> Result<(Inventory, u64), sqlx::Error> {
    let stock: Option<(i64,)> =
        sqlx::query_as("SELECT stock FROM products WHERE id = $1 FOR NO KEY UPDATE")
            .bind(product)
            .fetch_optional(&mut *conn)
            .await?;
    let stock = stock
        .map(|(stock,)| (product.to_owned(), stock as u64))
        .into_iter()
        .collect();

    // 行のロックを取った後の文で読む。上の SELECT の列に混ぜると、ロックを待つ前に評価されることがある
    let (now,): (i64,) = sqlx::query_as("SELECT extract(epoch FROM clock_timestamp())::bigint")
        .fetch_one(&mut *conn)
        .await?;

    let rows: Vec<(i64, String, String, i64, String, i64)> = sqlx::query_as(
        "SELECT id, owner, product, quantity, status, expires_at FROM reservations WHERE product = $1",
    )
    .bind(product)
    .fetch_all(&mut *conn)
    .await?;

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
        .collect::<Result<BTreeMap<_, _>, sqlx::Error>>()?;

    Ok((Inventory::restore(stock, reservations, next_id), now as u64))
}

/// 入荷の前に商品の行を作り、`load` でロックできるようにする。
/// 行がないまま初めての入荷が 2 つ重なると、どちらも在庫 0 を読んで書き、片方の入荷が消える。
/// 入荷が拒否されたらトランザクションごと取り消すので、在庫 0 の行は残らない
pub async fn ensure_product(conn: &mut PgConnection, product: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO products (id, stock) VALUES ($1, 0) ON CONFLICT (id) DO NOTHING")
        .bind(product)
        .execute(conn)
        .await?;
    Ok(())
}

/// 取り置きの商品を引く。取り置きの商品は変わらないので、ロックの前に読んでよい
pub async fn product_of(conn: &mut PgConnection, id: u64) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT product FROM reservations WHERE id = $1")
        .bind(id as i64)
        .fetch_optional(conn)
        .await?;
    Ok(row.map(|(product,)| product))
}

/// 商品の在庫を書く。行は `load` でロックした時点で必ずある。入荷では `ensure_product` が先に作る
pub async fn save_stock(
    conn: &mut PgConnection,
    inventory: &Inventory,
    product: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE products SET stock = $2 WHERE id = $1")
        .bind(product)
        .bind(inventory.stock_of(product) as i64)
        .execute(conn)
        .await?;
    Ok(())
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

/// 新しい取り置きを保存する。ID が使用済みなら主キーの重複で失敗させ、既存の取り置きを上書きしない
pub async fn insert_reservation(
    conn: &mut PgConnection,
    inventory: &Inventory,
    id: u64,
) -> Result<(), sqlx::Error> {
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
    .execute(conn)
    .await?;
    Ok(())
}

/// 確定・取り消しで変わるのは状態だけなので、持ち主と数量は書き換えない
pub async fn update_reservation_status(
    conn: &mut PgConnection,
    inventory: &Inventory,
    id: u64,
) -> Result<(), sqlx::Error> {
    let reservation = &inventory.reservations()[&id];
    sqlx::query("UPDATE reservations SET status = $1 WHERE id = $2")
        .bind(status_text(reservation.status))
        .bind(id as i64)
        .execute(conn)
        .await?;
    Ok(())
}

/// トークンから利用者 ID と管理者かどうかを引く。DB にはトークンの SHA-256 しかないので、照合も DB 側でハッシュして行う
pub async fn find_user(pool: &PgPool, token: &str) -> Result<Option<(String, bool)>, sqlx::Error> {
    sqlx::query_as("SELECT id, admin FROM users WHERE token_hash = sha256(convert_to($1, 'UTF8'))")
        .bind(token)
        .fetch_optional(pool)
        .await
}

/// 利用者を登録し、発行したトークンを返す。同じ ID がすでにいれば何もせず `None` を返す。
/// 上書きすると既存の利用者のトークンが入れ替わり、登録した人がその利用者になりすませる
pub async fn insert_user(
    pool: &PgPool,
    id: &str,
    admin: bool,
) -> Result<Option<String>, sqlx::Error> {
    // gen_random_uuid は暗号論的な乱数から作られる。2 つつなげて 244 ビットにする
    sqlx::query_scalar(
        "WITH issued AS (
             SELECT replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '') AS token
         )
         INSERT INTO users (id, token_hash, admin)
         SELECT $1, sha256(convert_to(token, 'UTF8')), $2 FROM issued
         ON CONFLICT (id) DO NOTHING
         RETURNING (SELECT token FROM issued)",
    )
    .bind(id)
    .bind(admin)
    .fetch_optional(pool)
    .await
}
