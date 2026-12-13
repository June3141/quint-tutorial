use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::api::extract::{CurrentUser, JsonBody, PathParam};
use crate::api::{ApiError, AppState};
use crate::services::inventory::InventoryService;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/products/{product}", get(get_product))
        .route("/products/{product}/restock", post(restock))
}

#[derive(Serialize)]
struct ProductResponse {
    stock: u64,
    available: u64,
}

async fn get_product(
    _user: CurrentUser,
    State(inventory): State<InventoryService>,
    PathParam(product): PathParam<String>,
) -> Result<Json<ProductResponse>, ApiError> {
    let stock = inventory.product(&product).await?;

    Ok(Json(ProductResponse {
        stock: stock.stock,
        available: stock.available,
    }))
}

#[derive(Deserialize)]
struct RestockRequest {
    quantity: u64,
}

async fn restock(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService>,
    PathParam(product): PathParam<String>,
    JsonBody(request): JsonBody<RestockRequest>,
) -> Result<StatusCode, ApiError> {
    inventory
        .restock(&actor, &product, request.quantity)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}
