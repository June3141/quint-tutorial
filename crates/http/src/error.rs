use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use stock_reservation_domain::inventory::InventoryError;
use stock_reservation_domain::user::UserError;
use stock_reservation_services::ServiceError;
use stock_reservation_services::ports::RepositoryError;

/// ハンドラが返す失敗。状態コードと本文の形はここだけで決める
#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    App(ServiceError),
}

impl From<ServiceError> for ApiError {
    fn from(error: ServiceError) -> Self {
        Self::App(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let error = match self {
            Self::Unauthorized => {
                return (
                    StatusCode::UNAUTHORIZED,
                    [(header::WWW_AUTHENTICATE, "Bearer")],
                    Json(json!({ "error": "missing or invalid token" })),
                )
                    .into_response();
            }
            Self::App(error) => error,
        };

        match &error {
            ServiceError::Inventory(inventory) => {
                let (status, code) = inventory_code(inventory);
                coded_error(status, code, error.to_string())
            }
            ServiceError::User(UserError::InvalidUserId) => {
                coded_error(StatusCode::BAD_REQUEST, "InvalidUserId", error.to_string())
            }
            ServiceError::User(UserError::AlreadyExists) => {
                coded_error(StatusCode::CONFLICT, "UserExists", error.to_string())
            }
            ServiceError::User(UserError::NotFound) => {
                coded_error(StatusCode::NOT_FOUND, "UserNotFound", error.to_string())
            }
            ServiceError::User(UserError::LastAdmin) => {
                coded_error(StatusCode::CONFLICT, "LastAdmin", error.to_string())
            }
            ServiceError::User(UserError::CannotDeleteSelf) => coded_error(
                StatusCode::BAD_REQUEST,
                "CannotDeleteSelf",
                error.to_string(),
            ),
            ServiceError::TooManyItems { .. } => {
                coded_error(StatusCode::BAD_REQUEST, "TooManyItems", error.to_string())
            }
            ServiceError::InvalidProduct => {
                coded_error(StatusCode::BAD_REQUEST, "InvalidProduct", error.to_string())
            }
            ServiceError::InvalidPageSize { .. } => coded_error(
                StatusCode::BAD_REQUEST,
                "InvalidPageSize",
                error.to_string(),
            ),
            ServiceError::Unauthorized => Self::Unauthorized.into_response(),
            ServiceError::Forbidden => (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": error.to_string() })),
            )
                .into_response(),
            ServiceError::Repository(RepositoryError::Busy) => coded_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Busy",
                RepositoryError::Busy.to_string(),
            ),
            // 接続先や SQL が漏れないよう、詳細はログにだけ出す
            ServiceError::Repository(source) => {
                tracing::error!(error = %source, "repository error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "internal server error" })),
                )
                    .into_response()
            }
        }
    }
}

// code は spec の Outcome と同じ名前にする。変えるとクライアントと spec の対応が切れる
fn inventory_code(error: &InventoryError) -> (StatusCode, &'static str) {
    match error {
        InventoryError::AvailableShortage { .. } => (StatusCode::CONFLICT, "AvailableShortage"),
        InventoryError::InvalidQuantity => (StatusCode::BAD_REQUEST, "InvalidQuantity"),
        InventoryError::NotFound { .. } => (StatusCode::NOT_FOUND, "NotFound"),
        InventoryError::NotReserved { .. } => (StatusCode::CONFLICT, "NotReserved"),
        InventoryError::StockLimitExceeded { .. } => (StatusCode::CONFLICT, "StockLimitExceeded"),
        InventoryError::Expired { .. } => (StatusCode::CONFLICT, "Expired"),
    }
}

/// 拒否の本文。`code` はクライアントが分岐に使う固定の名前、`error` は人が読む説明
fn coded_error(status: StatusCode, code: &str, message: String) -> Response {
    (status, Json(json!({ "code": code, "error": message }))).into_response()
}
