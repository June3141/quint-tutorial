use axum::{Router, routing::get};

use crate::AppState;
use stock_reservation_services::ports::{InventoryUnitOfWork, UserRepository};

pub fn router<I: InventoryUnitOfWork, U: UserRepository>() -> Router<AppState<I, U>> {
    Router::new().route("/health", get(health))
}

async fn health() -> &'static str {
    "ok"
}
