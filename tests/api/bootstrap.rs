use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::create_admin;
use stock_reservation_api::domain::user::UserError;
use stock_reservation_api::services::ServiceError;

use crate::client::send_as;

// 利用者が 1 人もいない DB で、最初の管理者を API を通さずに作る
#[sqlx::test]
async fn created_admin_can_use_admin_api(pool: PgPool) {
    let issued = create_admin(pool.clone(), "root".to_owned()).await.unwrap();
    let app = stock_reservation_api::app(pool);

    let (status, body) = send_as(
        &app,
        Some(&issued.token),
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

// 既存の利用者を上書きすると、その人のトークンが入れ替わり、なりすましになる
#[sqlx::test]
async fn creating_existing_admin_is_rejected(pool: PgPool) {
    create_admin(pool.clone(), "root".to_owned()).await.unwrap();

    let result = create_admin(pool, "root".to_owned()).await;
    assert!(
        matches!(result, Err(ServiceError::User(UserError::AlreadyExists))),
        "{result:?}"
    );
}
