use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::client::{app, restock, send};

// 商品ごとの在庫は互いに独立している。ある商品の在庫で、別の商品の取り置きは受けない
#[sqlx::test]
async fn products_are_independent(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;

    let (status, response) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": "banana", "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(response["code"], "AvailableShortage");

    send(
        &app,
        "POST",
        "/products/banana/restock",
        Some(json!({ "quantity": 3 })),
    )
    .await;
    let (status, body) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": "banana", "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = body["id"].as_u64().unwrap();
    send(&app, "POST", &format!("/reservations/{id}/confirm"), None).await;

    let (_, body) = send(&app, "GET", &format!("/reservations/{id}"), None).await;
    assert_eq!(
        body,
        json!({"id": id, "product": "banana", "quantity": 2, "status": "confirmed"})
    );
    let (_, body) = send(&app, "GET", "/products/banana", None).await;
    assert_eq!(body, json!({"stock": 1, "available": 1}));
    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 5, "available": 5}));
}

// 入荷したことのない商品は、在庫 0 として見える。存在を区別する 404 は返さない
#[sqlx::test]
async fn unknown_product_has_no_stock(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "GET", "/products/unknown", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": 0, "available": 0}));
}

// PostgreSQL の文字列は NUL 文字を持てない。DB に渡すと 500 になるので、入力の誤りとして先に拒む
#[sqlx::test]
async fn product_with_nul_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    for (method, uri, body) in [
        ("GET", "/products/apple%00", None),
        (
            "POST",
            "/products/apple%00/restock",
            Some(json!({ "quantity": 1 })),
        ),
        (
            "POST",
            "/reservations",
            Some(json!({ "product": "apple\0", "quantity": 1 })),
        ),
        (
            "POST",
            "/reservations/batch",
            Some(json!({ "items": [{ "product": "apple\0", "quantity": 1 }] })),
        ),
    ] {
        let (status, response) = send(&app, method, uri, body).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{method} {uri}: {response}"
        );
        assert_eq!(response["code"], "InvalidProduct", "{method} {uri}");
    }
}
