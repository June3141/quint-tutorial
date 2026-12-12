use std::collections::BTreeMap;

use sqlx::{PgConnection, PgPool};

use crate::domain::inventory::{Inventory, Reservation, Status};

// u64 と BIGINT の変換は `as` で済ませる。ドメインが在庫を i64::MAX 以下に抑え、
// 変換で負の値になっても CHECK 制約が書き込みを拒むので、壊れた値は保存されない。

/// inventory の行を FOR UPDATE でロックしてから全体を読む。トランザクションの中で呼ぶこと。
/// 行ロックが書き込みどうしを直列化するので、読んで書き戻す間に他の更新が割り込まない。
///
/// 読み取りだけの API もこれを使う。ロックを取らずに読むと、在庫数と取り置きを別々の時点で読み、
/// その間にコミットされた確定の分だけ販売可能数がずれる。
/// 商品と取り置きは inventory の行をロックした後に読むこと。分離レベルは PostgreSQL 既定の READ COMMITTED を前提とし、
/// ロックを待った後の文は、直前にロックを持っていたトランザクションのコミットまで見える。
// shortcut: 取り置きを毎回すべて読むので、件数に比例して遅くなる。取り置きが数万件を超えたら、
// 販売可能数を集計クエリで求め、対象の取り置き 1 行だけを読む形に変える
pub async fn load(conn: &mut PgConnection) -> Result<Inventory, sqlx::Error> {
    let (next_id,): (i64,) = sqlx::query_as("SELECT next_id FROM inventory FOR UPDATE")
        .fetch_one(&mut *conn)
        .await?;

    let products: Vec<(String, i64)> = sqlx::query_as("SELECT id, stock FROM products")
        .fetch_all(&mut *conn)
        .await?;
    let stock = products
        .into_iter()
        .map(|(id, stock)| (id, stock as u64))
        .collect();

    let rows: Vec<(i64, String, String, i64, String)> =
        sqlx::query_as("SELECT id, owner, product, quantity, status FROM reservations")
            .fetch_all(&mut *conn)
            .await?;

    let reservations = rows
        .into_iter()
        .map(|(id, owner, product, quantity, status)| {
            let status = match status.as_str() {
                "reserved" => Status::Reserved,
                "confirmed" => Status::Confirmed,
                "cancelled" => Status::Cancelled,
                other => {
                    return Err(sqlx::Error::Decode(
                        format!("unknown reservation status: {other}").into(),
                    ));
                }
            };
            Ok((
                id as u64,
                Reservation {
                    owner,
                    product,
                    quantity: quantity as u64,
                    status,
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;

    Ok(Inventory::restore(stock, reservations, next_id as u64))
}

/// 商品の在庫を書く。初めて入荷した商品はここで行ができる
pub async fn save_stock(
    conn: &mut PgConnection,
    inventory: &Inventory,
    product: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO products (id, stock) VALUES ($1, $2)
         ON CONFLICT (id) DO UPDATE SET stock = EXCLUDED.stock",
    )
    .bind(product)
    .bind(inventory.stock_of(product) as i64)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn save_next_id(
    conn: &mut PgConnection,
    inventory: &Inventory,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE inventory SET next_id = $1")
        .bind(inventory.next_id() as i64)
        .execute(conn)
        .await?;
    Ok(())
}

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Reserved => "reserved",
        Status::Confirmed => "confirmed",
        Status::Cancelled => "cancelled",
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
        "INSERT INTO reservations (id, owner, product, quantity, status) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id as i64)
    .bind(&reservation.owner)
    .bind(&reservation.product)
    .bind(reservation.quantity as i64)
        .bind(status_text(reservation.status))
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
