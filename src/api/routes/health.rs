use axum::{Router, routing::get};

use crate::api::AppState;
use crate::services::ports::{InventoryUnitOfWork, UserRepository};

pub fn router<I: InventoryUnitOfWork, U: UserRepository>() -> Router<AppState<I, U>> {
    Router::new().route("/health", get(health))
}

async fn health() -> &'static str {
    "ok"
}
