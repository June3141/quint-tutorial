use std::time::Duration;

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::domain::inventory::RESERVATION_TTL;

use crate::client::{ALICE, BOB, app, reserve_as, restock, send, send_as, warm_up};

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

// spec/concurrency/expiry_clock.qnt の staleStartConfirmsExpiredTest を実装で確かめる。
// 確定がロックを待つ間に期限が過ぎたら、ロックの前の時刻ではまだ期限内でも、期限切れとして拒否する
#[sqlx::test]
async fn confirm_that_waited_past_expiry_is_expired(pool: PgPool) {
    warm_up(&pool).await;
    let app = app(pool.clone()).await;
    restock(&app, 1).await;
    let id = reserve_as(&app, ALICE, 1).await;
    sqlx::query(
        "UPDATE reservations SET expires_at = extract(epoch FROM clock_timestamp())::bigint + 2 WHERE id = $1",
    )
    .bind(id as i64)
    .execute(&pool)
    .await
    .unwrap();

    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM products WHERE id = 'apple' FOR NO KEY UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let confirm = tokio::spawn({
        let app = app.clone();
        async move {
            send_as(
                &app,
                Some(ALICE),
                "POST",
                &format!("/reservations/{id}/confirm"),
                None,
            )
            .await
        }
    });
    // 期限は秒単位なので、確定が始まってから 2 秒を確実に越えるまでロックを持ち続ける
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!confirm.is_finished(), "confirm did not wait for the lock");
    holder.rollback().await.unwrap();

    let (status, body) = confirm.await.unwrap();
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "Expired");
}

// 期限の近い取り置きも、期限までは販売可能数から引く。読む取り置きを期限で絞っても、期限内のものを取りこぼさない
#[sqlx::test]
async fn reservation_near_expiry_still_holds_stock(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 1).await;
    let id = reserve_as(&app, ALICE, 1).await;
    sqlx::query(
        "UPDATE reservations SET expires_at = extract(epoch FROM clock_timestamp())::bigint + 5 WHERE id = $1",
    )
    .bind(id as i64)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["available"], 0);

    let (status, body) = send_as(
        &app,
        Some(BOB),
        "POST",
        "/reservations",
        Some(json!({ "product": "apple", "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AvailableShortage");
}

// 終わった取り置きを読まなくなっても、確定済みの取り置きは照会でき、もう一度確定すると NotReserved を返す
#[sqlx::test]
async fn confirmed_reservation_is_still_found(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 1).await;
    let id = reserve_as(&app, ALICE, 1).await;
    send_as(
        &app,
        Some(ALICE),
        "POST",
        &format!("/reservations/{id}/confirm"),
        None,
    )
    .await;

    let (status, body) = send_as(
        &app,
        Some(ALICE),
        "GET",
        &format!("/reservations/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "confirmed");

    let (status, body) = send_as(
        &app,
        Some(ALICE),
        "POST",
        &format!("/reservations/{id}/confirm"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "NotReserved");
}
