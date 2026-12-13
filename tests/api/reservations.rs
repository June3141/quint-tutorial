use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::domain::inventory::MAX_STOCK;

use crate::client::{ALICE, BOB, PRODUCT, app, reserve, reserve_as, restock, send, send_as};

#[sqlx::test]
async fn restock_increases_stock_and_available(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": 0, "available": 0}));

    let quantity = 5;
    let (status, _) = send(
        &app,
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": quantity })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": quantity, "available": quantity}));
}

#[sqlx::test]
async fn reserve_returns_id_and_decreases_available(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;

    let reserved = 2;
    let (status, body) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": reserved })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body, json!({"id": 0}));

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": stock, "available": stock - reserved}));
}

#[sqlx::test]
async fn get_reservation_returns_quantity_and_status(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 2).await;

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": 2, "status": "reserved"})
    );
}

#[sqlx::test]
async fn confirm_reduces_stock(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;
    let reserved = 2;
    reserve(&app, reserved).await;

    let (status, _) = send(&app, "POST", "/reservations/0/confirm", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"stock": stock - reserved, "available": stock - reserved})
    );

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": reserved, "status": "confirmed"})
    );
}

#[sqlx::test]
async fn cancel_restores_available(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;
    let reserved = 2;
    reserve(&app, reserved).await;

    let (status, _) = send(&app, "POST", "/reservations/0/cancel", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": stock, "available": stock}));

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": reserved, "status": "cancelled"})
    );
}

#[sqlx::test]
async fn reserve_over_available_is_conflict(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;
    let (_, before) = send(&app, "GET", "/products/apple", None).await;

    let (status, _) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": stock + 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, after) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(after, before);
}

// 取り置きが 1 件もないと available == stock なので、在庫数と比べる誤りを区別できない。
// 先に取り置いてから、在庫数以内だが販売可能数を超える数量を試す
#[sqlx::test]
async fn reserve_over_available_with_reservations_is_conflict(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 3).await;

    let (status, _) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 5, "available": 2}));
}

#[sqlx::test]
async fn confirmed_reservation_cannot_change(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 2).await;
    send(&app, "POST", "/reservations/0/confirm", None).await;
    let (_, inventory_before) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_before) = send(&app, "GET", "/reservations/0", None).await;

    for action in ["confirm", "cancel"] {
        let uri = format!("/reservations/0/{action}");
        let (status, _) = send(&app, "POST", &uri, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}");
    }

    let (_, inventory_after) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_after) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(inventory_after, inventory_before);
    assert_eq!(reservation_after, reservation_before);
}

#[sqlx::test]
async fn cancelled_reservation_cannot_change(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 2).await;
    send(&app, "POST", "/reservations/0/cancel", None).await;
    let (_, inventory_before) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_before) = send(&app, "GET", "/reservations/0", None).await;

    for action in ["confirm", "cancel"] {
        let uri = format!("/reservations/0/{action}");
        let (status, _) = send(&app, "POST", &uri, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}");
    }

    let (_, inventory_after) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_after) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(inventory_after, inventory_before);
    assert_eq!(reservation_after, reservation_before);
}

#[sqlx::test]
async fn zero_quantity_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    for uri in ["/products/apple/restock", "/reservations"] {
        let (status, _) = send(
            &app,
            "POST",
            uri,
            Some(json!({ "product": PRODUCT, "quantity": 0 })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 0, "available": 0}));
}

#[sqlx::test]
async fn unknown_reservation_is_not_found(pool: PgPool) {
    let app = app(pool).await;

    for (method, uri) in [
        ("GET", "/reservations/0"),
        ("POST", "/reservations/0/confirm"),
        ("POST", "/reservations/0/cancel"),
    ] {
        let (status, _) = send(&app, method, uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
}

#[sqlx::test]
async fn rejected_body_returns_json_error(pool: PgPool) {
    let app = app(pool).await;

    // `send` は妥当な JSON しか送れないため、空 body を壊れた JSON の代わりにする
    for (body, expected) in [
        (Some(json!({})), StatusCode::UNPROCESSABLE_ENTITY),
        (
            Some(json!({ "product": PRODUCT, "quantity": -1 })),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (None, StatusCode::BAD_REQUEST),
    ] {
        for uri in ["/products/apple/restock", "/reservations"] {
            let (status, response) = send(&app, "POST", uri, body.clone()).await;
            assert_eq!(status, expected, "{uri} {body:?}");
            assert!(response["error"].is_string(), "{uri} {body:?}: {response}");
        }
    }
}

#[sqlx::test]
async fn restock_over_stock_limit_is_conflict(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, MAX_STOCK).await;
    let (_, before) = send(&app, "GET", "/products/apple", None).await;

    let (status, _) = send(
        &app,
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, after) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after, before);
}

#[sqlx::test]
async fn rejected_path_returns_json_error(pool: PgPool) {
    let app = app(pool).await;

    for (method, uri) in [
        ("GET", "/reservations/abc"),
        ("POST", "/reservations/abc/confirm"),
        ("POST", "/reservations/abc/cancel"),
    ] {
        let (status, response) = send(&app, method, uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {uri}");
        assert!(response["error"].is_string(), "{method} {uri}: {response}");
    }
}

#[sqlx::test]
async fn database_failure_returns_json_error(pool: PgPool) {
    let app = app(pool.clone()).await;
    pool.close().await;

    for (method, uri, body) in [
        ("GET", "/products/apple", None),
        (
            "POST",
            "/products/apple/restock",
            Some(json!({ "quantity": 1 })),
        ),
        (
            "POST",
            "/reservations",
            Some(json!({ "product": PRODUCT, "quantity": 1 })),
        ),
        ("GET", "/reservations/0", None),
        ("POST", "/reservations/0/confirm", None),
        ("POST", "/reservations/0/cancel", None),
    ] {
        let (status, response) = send(&app, method, uri, body).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{method} {uri}");
        assert!(response["error"].is_string(), "{method} {uri}: {response}");
    }
}

// next_id が既存の ID より小さく戻っていると、新しい取り置きが既存の ID を受け取る。
// そのとき既存の取り置きを黙って上書きせず、失敗させる。DB を手で直した後やバックアップの復元で起こりうる
#[sqlx::test]
async fn reserve_with_used_id_fails_without_overwriting(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 5).await;
    reserve_as(&app, ALICE, 1).await;
    sqlx::query("SELECT setval('reservation_ids', 0, false)")
        .execute(&pool)
        .await
        .unwrap();

    let (status, _) = send_as(
        &app,
        Some(BOB),
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

    let (status, body) = send_as(&app, Some(ALICE), "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": 1, "status": "reserved"})
    );
    let (status, _) = send_as(&app, Some(BOB), "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// 拒否の理由は spec の outcome と同じ名前の code で返す。409 は理由が 3 つあり、状態コードだけでは区別できない
#[sqlx::test]
async fn rejection_carries_spec_outcome_as_code(pool: PgPool) {
    let app = app(pool).await;
    // 確定で在庫が 1 減るので、上限まで入荷しておくと、残りの余裕は 1 になる
    restock(&app, MAX_STOCK).await;
    let confirmed = reserve(&app, 1).await;
    send(
        &app,
        "POST",
        &format!("/reservations/{confirmed}/confirm"),
        None,
    )
    .await;

    for (method, uri, body, status, code) in [
        (
            "POST",
            "/reservations".to_string(),
            Some(json!({ "product": PRODUCT, "quantity": 0 })),
            StatusCode::BAD_REQUEST,
            "InvalidQuantity",
        ),
        (
            "POST",
            "/reservations/99/confirm".to_string(),
            None,
            StatusCode::NOT_FOUND,
            "NotFound",
        ),
        (
            "POST",
            format!("/reservations/{confirmed}/cancel"),
            None,
            StatusCode::CONFLICT,
            "NotReserved",
        ),
        (
            "POST",
            "/reservations".to_string(),
            Some(json!({ "product": PRODUCT, "quantity": MAX_STOCK })),
            StatusCode::CONFLICT,
            "AvailableShortage",
        ),
        (
            "POST",
            "/products/apple/restock".to_string(),
            Some(json!({ "quantity": 2 })),
            StatusCode::CONFLICT,
            "StockLimitExceeded",
        ),
    ] {
        let (actual, response) = send(&app, method, &uri, body).await;
        assert_eq!(actual, status, "{method} {uri}: {response}");
        assert_eq!(response["code"], code, "{method} {uri}: {response}");
        assert!(response["error"].is_string(), "{method} {uri}: {response}");
    }
}
