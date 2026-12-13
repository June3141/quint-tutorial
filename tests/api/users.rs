use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::client::{ALICE, app, send, send_as};

#[sqlx::test]
async fn admin_registers_user_with_issued_token(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "carol" }))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let token = body["token"].as_str().expect("token is a string");
    assert!(
        token.len() >= 32,
        "token is too short to be unguessable: {token}"
    );

    let (status, body) = send_as(
        &app,
        Some(token),
        "POST",
        "/reservations",
        Some(json!({ "product": "apple", "quantity": 1 })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "registered user is authenticated: {body}"
    );

    // admin を指定しなければ一般利用者になる
    let (status, _) = send_as(
        &app,
        Some(token),
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn registered_admin_can_restock(pool: PgPool) {
    let app = app(pool).await;

    let (_, body) = send(
        &app,
        "POST",
        "/users",
        Some(json!({ "id": "dave", "admin": true })),
    )
    .await;
    let token = body["token"].as_str().expect("token is a string");

    let (status, body) = send_as(
        &app,
        Some(token),
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[sqlx::test]
async fn issued_tokens_differ(pool: PgPool) {
    let app = app(pool).await;

    let (_, carol) = send(&app, "POST", "/users", Some(json!({ "id": "carol" }))).await;
    let (_, dave) = send(&app, "POST", "/users", Some(json!({ "id": "dave" }))).await;
    assert_ne!(carol["token"], dave["token"]);
}

#[sqlx::test]
async fn only_admin_can_register_user(pool: PgPool) {
    let app = app(pool).await;

    let (status, _) = send_as(
        &app,
        Some(ALICE),
        "POST",
        "/users",
        Some(json!({ "id": "mallory", "admin": true })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

// 既存の利用者を上書きすると、その人のトークンが別人の手に渡る
#[sqlx::test]
async fn registering_existing_user_is_conflict_and_keeps_token(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "alice" }))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "UserExists");

    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn empty_user_id_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "InvalidUserId");
}
