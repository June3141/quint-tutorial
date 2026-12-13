use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::domain::inventory::RESERVATION_TTL;

use crate::client::{ALICE, BOB, app, reserve_as, restock, send, send_as};

/// 取り置きの期限を過去にずらす。実時間で 900 秒待たずに期限切れを作る
async fn expire(pool: &PgPool, id: u64) {
    sqlx::query("UPDATE reservations SET expires_at = 0 WHERE id = $1")
        .bind(id as i64)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn reservation_expires_ttl_after_creation(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 1).await;
    reserve_as(&app, ALICE, 1).await;

    let (remaining,): (i64,) = sqlx::query_as(
        "SELECT expires_at - extract(epoch FROM clock_timestamp())::bigint FROM reservations",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ttl = RESERVATION_TTL as i64;
    assert!((ttl - 5..=ttl).contains(&remaining), "{remaining}");
}

// 期限切れの取り置きは、誰も操作しなくても販売可能数に戻り、別の人が取り置ける。元の持ち主は確定も取り消しもできない
#[sqlx::test]
async fn expired_reservation_returns_to_available(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 1).await;
    let id = reserve_as(&app, ALICE, 1).await;
    expire(&pool, id).await;

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 1, "available": 1}));

    for action in ["confirm", "cancel"] {
        let (status, body) = send_as(
            &app,
            Some(ALICE),
            "POST",
            &format!("/reservations/{id}/{action}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}: {body}");
        assert_eq!(body["code"], "Expired", "{action}");
    }

    reserve_as(&app, BOB, 1).await;
    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 1, "available": 0}));
}

// 期限切れでも DB の状態は取り置き中のまま。照会では期限切れと分かるように返す
#[sqlx::test]
async fn expired_reservation_shows_expired_status(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 1).await;
    let id = reserve_as(&app, ALICE, 1).await;
    expire(&pool, id).await;

    let (status, body) = send_as(
        &app,
        Some(ALICE),
        "GET",
        &format!("/reservations/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "expired", "{body}");
}
