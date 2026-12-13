use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::extract::{CurrentUser, JsonBody, PathParam};
use crate::{ApiError, AppState};
use stock_reservation_services::inventory::{InventoryCommands, InventoryQueries};
use stock_reservation_services::ports::{InventoryReader, InventoryUnitOfWork, UserRepository};

pub fn router<I: InventoryUnitOfWork, R: InventoryReader, U: UserRepository>()
-> Router<AppState<I, R, U>> {
    Router::new()
        .route("/products/{product}", get(get_product::<R>))
        .route("/products/{product}/restock", post(restock::<I>))
}

#[derive(Serialize)]
struct ProductResponse {
    stock: u64,
    available: u64,
}

async fn get_product<R: InventoryReader>(
    _user: CurrentUser,
    State(inventory): State<InventoryQueries<R>>,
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
    State(inventory): State<InventoryCommands<I>>,
    PathParam(product): PathParam<String>,
    JsonBody(request): JsonBody<RestockRequest>,
) -> Result<StatusCode, ApiError> {
    inventory
        .restock(&actor, &product, request.quantity)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}
