use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::client::{ALICE, BOB, app, reserve_as, restock, send_as};

fn ids(body: &Value) -> Vec<u64> {
    body["items"]
        .as_array()
        .expect("items is an array")
        .iter()
        .map(|item| item["id"].as_u64().unwrap())
        .collect()
}

#[sqlx::test]
async fn lists_only_own_reservations_in_id_order(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    let first = reserve_as(&app, ALICE, 1).await;
    reserve_as(&app, BOB, 1).await;
    let second = reserve_as(&app, ALICE, 2).await;

    let (status, body) = send_as(&app, Some(ALICE), "GET", "/reservations", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({
            "items": [
                { "id": first, "product": "apple", "quantity": 1, "status": "reserved" },
                { "id": second, "product": "apple", "quantity": 2, "status": "reserved" },
            ],
            "next": null,
        })
    );
}

// next を after に渡すと続きが返る。最後のページでは next が null になる
#[sqlx::test]
async fn pages_follow_next(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    let mut all = Vec::new();
    for _ in 0..3 {
        all.push(reserve_as(&app, ALICE, 1).await);
    }

    let (status, body) = send_as(&app, Some(ALICE), "GET", "/reservations?limit=2", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), all[..2]);
    let next = body["next"]
        .as_u64()
        .expect("next is set while more remain");

    let (status, body) = send_as(
        &app,
        Some(ALICE),
        "GET",
        &format!("/reservations?limit=2&after={next}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), all[2..]);
    assert_eq!(body["next"], Value::Null);
}

#[sqlx::test]
async fn listing_shows_confirmed_and_expired_status(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 5).await;
    let confirmed = reserve_as(&app, ALICE, 1).await;
    let expired = reserve_as(&app, ALICE, 1).await;
    send_as(
        &app,
        Some(ALICE),
        "POST",
        &format!("/reservations/{confirmed}/confirm"),
        None,
    )
    .await;
    sqlx::query("UPDATE reservations SET expires_at = 0 WHERE id = $1")
        .bind(expired as i64)
        .execute(&pool)
        .await
        .unwrap();

    let (_, body) = send_as(&app, Some(ALICE), "GET", "/reservations", None).await;
    let statuses: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["confirmed", "expired"]);
}

// 1 回で返す件数に上限を置かないと、1 つのリクエストで全件を読ませられる
#[sqlx::test]
async fn page_size_out_of_range_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    for limit in [0, 101] {
        let (status, body) = send_as(
            &app,
            Some(ALICE),
            "GET",
            &format!("/reservations?limit={limit}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "limit {limit}: {body}");
        assert_eq!(body["code"], "InvalidPageSize");
    }
}

#[sqlx::test]
async fn malformed_query_is_bad_request_with_json_body(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send_as(&app, Some(ALICE), "GET", "/reservations?limit=many", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string(), "{body}");
}

// ID は保存先の BIGINT に収まる。それより大きい after の後ろには何もないので、空のページを返す。
// 先頭に戻ると、ページを順にめくるクライアントが同じページを読み直し続ける
#[sqlx::test]
async fn after_beyond_every_id_is_empty_page(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 1).await;
    reserve_as(&app, ALICE, 1).await;

    for after in [i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX] {
        let (status, body) = send_as(
            &app,
            Some(ALICE),
            "GET",
            &format!("/reservations?after={after}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{after}: {body}");
        assert_eq!(body, json!({ "items": [], "next": null }), "{after}");
    }
}
