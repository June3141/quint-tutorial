use std::collections::BTreeMap;

use sqlx::PgConnection;

use crate::domain::inventory::{Inventory, Reservation, Status};

// u64 と BIGINT の変換は `as` で済ませる。ドメインが在庫を i64::MAX 以下に抑え、
// 万一負に化けても CHECK 制約が書き込みを拒むので、壊れた値は保存されない。

/// 在庫行を FOR UPDATE で押さえてから全体を読む。トランザクションの中で呼ぶこと。
/// 行ロックが書き込みどうしを直列化するので、読んで書き戻す間に他の更新が割り込まない。
// shortcut: 予約を毎回すべて読むので予約数に比例して遅くなる。予約が数万件を超えたら、
// 利用可能数を集計クエリで求め、対象の予約 1 行だけを読む形に変える
pub async fn load(conn: &mut PgConnection) -> Result<Inventory, sqlx::Error> {
    let (stock, next_id): (i64, i64) =
        sqlx::query_as("SELECT stock, next_id FROM inventory FOR UPDATE")
            .fetch_one(&mut *conn)
            .await?;

    let rows: Vec<(i64, i64, String)> =
        sqlx::query_as("SELECT id, quantity, status FROM reservations")
            .fetch_all(&mut *conn)
            .await?;

    let reservations = rows
        .into_iter()
        .map(|(id, quantity, status)| {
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
                    quantity: quantity as u64,
                    status,
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;

    Ok(Inventory::restore(
        stock as u64,
        reservations,
        next_id as u64,
    ))
}

pub async fn save_stock(conn: &mut PgConnection, inventory: &Inventory) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE inventory SET stock = $1, next_id = $2")
        .bind(inventory.stock() as i64)
        .bind(inventory.next_id() as i64)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn save_reservation(
    conn: &mut PgConnection,
    inventory: &Inventory,
    id: u64,
) -> Result<(), sqlx::Error> {
    let reservation = &inventory.reservations()[&id];
    let status = match reservation.status {
        Status::Reserved => "reserved",
        Status::Confirmed => "confirmed",
        Status::Cancelled => "cancelled",
    };

    sqlx::query(
        "INSERT INTO reservations (id, quantity, status) VALUES ($1, $2, $3)
         ON CONFLICT (id) DO UPDATE SET status = EXCLUDED.status",
    )
    .bind(id as i64)
    .bind(reservation.quantity as i64)
    .bind(status)
    .execute(conn)
    .await?;
    Ok(())
}
