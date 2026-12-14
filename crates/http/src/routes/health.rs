use axum::{Router, routing::get};

use crate::AppState;
use stock_reservation_services::ports::{InventoryReader, InventoryUnitOfWork, UserRepository};

pub fn router<I: InventoryUnitOfWork, R: InventoryReader, U: UserRepository>()
-> Router<AppState<I, R, U>> {
    Router::new().route("/health", get(health))
}

async fn health() -> &'static str {
    "ok"
}
