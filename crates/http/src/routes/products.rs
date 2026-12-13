use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::extract::{CurrentUser, JsonBody, PathParam};
use crate::{ApiError, AppState};
use stock_reservation_services::inventory::InventoryService;
use stock_reservation_services::ports::{InventoryUnitOfWork, UserRepository};

pub fn router<I: InventoryUnitOfWork, U: UserRepository>() -> Router<AppState<I, U>> {
    Router::new()
        .route("/products/{product}", get(get_product::<I>))
        .route("/products/{product}/restock", post(restock::<I>))
}

#[derive(Serialize)]
struct ProductResponse {
    stock: u64,
    available: u64,
}

async fn get_product<I: InventoryUnitOfWork>(
    _user: CurrentUser,
    State(inventory): State<InventoryService<I>>,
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

async fn restock<I: InventoryUnitOfWork>(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService<I>>,
    PathParam(product): PathParam<String>,
    JsonBody(request): JsonBody<RestockRequest>,
) -> Result<StatusCode, ApiError> {
    inventory
        .restock(&actor, &product, request.quantity)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}
