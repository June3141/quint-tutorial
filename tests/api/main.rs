use axum::http::StatusCode;
use serde_json::json;
use stock_reservation_api::http;

use client::send;

mod client;

#[tokio::test]
async fn restock_increases_stock_and_available() {
    let app = http::router();

    let (status, body) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": 0, "available": 0}));

    let quantity = 5;
    let (status, _) = send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": quantity })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": quantity, "available": quantity}));
}

#[tokio::test]
async fn reserve_returns_id_and_decreases_available() {
    let app = http::router();
    let stock = 5;
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": stock })),
    )
    .await;

    let reserved = 2;
    let (status, body) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": reserved })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body, json!({"id": 0}));

    let (status, body) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": stock, "available": stock - reserved}));
}

#[tokio::test]
async fn get_reservation_returns_quantity_and_status() {
    let app = http::router();
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": 5 })),
    )
    .await;
    send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": 2 })),
    )
    .await;

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"id": 0, "quantity": 2, "status": "reserved"}));
}

#[tokio::test]
async fn confirm_reduces_stock() {
    let app = http::router();
    let stock = 5;
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": stock })),
    )
    .await;
    let reserved = 2;
    send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": reserved })),
    )
    .await;

    let (status, _) = send(&app, "POST", "/reservations/0/confirm", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"stock": stock - reserved, "available": stock - reserved})
    );

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "quantity": reserved, "status": "confirmed"})
    );
}

#[tokio::test]
async fn cancel_restores_available() {
    let app = http::router();
    let stock = 5;
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": stock })),
    )
    .await;
    let reserved = 2;
    send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": reserved })),
    )
    .await;

    let (status, _) = send(&app, "POST", "/reservations/0/cancel", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": stock, "available": stock}));

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "quantity": reserved, "status": "cancelled"})
    );
}

#[tokio::test]
async fn reserve_over_available_is_conflict() {
    let app = http::router();
    let stock = 5;
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": stock })),
    )
    .await;
    let (_, before) = send(&app, "GET", "/inventory", None).await;

    let (status, _) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": stock + 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, after) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(after, before);
}

#[tokio::test]
async fn confirmed_reservation_cannot_change() {
    let app = http::router();
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": 5 })),
    )
    .await;
    send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": 2 })),
    )
    .await;
    send(&app, "POST", "/reservations/0/confirm", None).await;
    let (_, inventory_before) = send(&app, "GET", "/inventory", None).await;
    let (_, reservation_before) = send(&app, "GET", "/reservations/0", None).await;

    for action in ["confirm", "cancel"] {
        let uri = format!("/reservations/0/{action}");
        let (status, _) = send(&app, "POST", &uri, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}");
    }

    let (_, inventory_after) = send(&app, "GET", "/inventory", None).await;
    let (_, reservation_after) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(inventory_after, inventory_before);
    assert_eq!(reservation_after, reservation_before);
}

#[tokio::test]
async fn cancelled_reservation_cannot_change() {
    let app = http::router();
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": 5 })),
    )
    .await;
    send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "quantity": 2 })),
    )
    .await;
    send(&app, "POST", "/reservations/0/cancel", None).await;
    let (_, inventory_before) = send(&app, "GET", "/inventory", None).await;
    let (_, reservation_before) = send(&app, "GET", "/reservations/0", None).await;

    for action in ["confirm", "cancel"] {
        let uri = format!("/reservations/0/{action}");
        let (status, _) = send(&app, "POST", &uri, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}");
    }

    let (_, inventory_after) = send(&app, "GET", "/inventory", None).await;
    let (_, reservation_after) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(inventory_after, inventory_before);
    assert_eq!(reservation_after, reservation_before);
}

#[tokio::test]
async fn zero_quantity_is_bad_request() {
    let app = http::router();

    for uri in ["/inventory/restock", "/reservations"] {
        let (status, _) = send(&app, "POST", uri, Some(json!({ "quantity": 0 }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }

    let (_, body) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(body, json!({"stock": 0, "available": 0}));
}

#[tokio::test]
async fn unknown_reservation_is_not_found() {
    let app = http::router();

    for (method, uri) in [
        ("GET", "/reservations/0"),
        ("POST", "/reservations/0/confirm"),
        ("POST", "/reservations/0/cancel"),
    ] {
        let (status, _) = send(&app, method, uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
}

#[tokio::test]
async fn rejected_body_returns_json_error() {
    let app = http::router();

    // `send` は妥当な JSON しか送れないため、空 body を壊れた JSON の代わりにする
    for (body, expected) in [
        (Some(json!({})), StatusCode::UNPROCESSABLE_ENTITY),
        (
            Some(json!({ "quantity": -1 })),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (None, StatusCode::BAD_REQUEST),
    ] {
        for uri in ["/inventory/restock", "/reservations"] {
            let (status, response) = send(&app, "POST", uri, body.clone()).await;
            assert_eq!(status, expected, "{uri} {body:?}");
            assert!(response["error"].is_string(), "{uri} {body:?}: {response}");
        }
    }
}

#[tokio::test]
async fn restock_over_stock_limit_is_conflict() {
    let app = http::router();
    send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": u64::MAX })),
    )
    .await;
    let (_, before) = send(&app, "GET", "/inventory", None).await;

    let (status, _) = send(
        &app,
        "POST",
        "/inventory/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, after) = send(&app, "GET", "/inventory", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after, before);
}

#[tokio::test]
async fn rejected_path_returns_json_error() {
    let app = http::router();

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
