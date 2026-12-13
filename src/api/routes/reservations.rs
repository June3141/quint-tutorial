use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::api::extract::{CurrentUser, JsonBody, PathParam};
use crate::api::{ApiError, AppState};
use crate::services::inventory::{InventoryService, ReservationRequest, ReservationState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reservations", post(reserve))
        .route("/reservations/batch", post(reserve_batch))
        .route("/reservations/{id}", get(get_reservation))
        .route("/reservations/{id}/confirm", post(confirm))
        .route("/reservations/{id}/cancel", post(cancel))
}

#[derive(Deserialize)]
struct ReserveRequest {
    product: String,
    quantity: u64,
}

impl From<ReserveRequest> for ReservationRequest {
    fn from(request: ReserveRequest) -> Self {
        Self {
            product: request.product,
            quantity: request.quantity,
        }
    }
}

#[derive(Serialize)]
struct ReserveResponse {
    id: u64,
}

async fn reserve(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService>,
    JsonBody(request): JsonBody<ReserveRequest>,
) -> Result<(StatusCode, Json<ReserveResponse>), ApiError> {
    let id = inventory.reserve(&actor, &request.into()).await?;

    Ok((StatusCode::CREATED, Json(ReserveResponse { id })))
}

#[derive(Deserialize)]
struct BatchReserveRequest {
    items: Vec<ReserveRequest>,
}

#[derive(Serialize)]
struct BatchReserveResponse {
    ids: Vec<u64>,
}

async fn reserve_batch(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService>,
    JsonBody(request): JsonBody<BatchReserveRequest>,
) -> Result<(StatusCode, Json<BatchReserveResponse>), ApiError> {
    let requests: Vec<ReservationRequest> = request.items.into_iter().map(Into::into).collect();
    let ids = inventory.reserve_batch(&actor, &requests).await?;

    Ok((StatusCode::CREATED, Json(BatchReserveResponse { ids })))
}

#[derive(Serialize)]
struct ReservationResponse {
    id: u64,
    product: String,
    quantity: u64,
    status: ReservationStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ReservationStatus {
    Reserved,
    Confirmed,
    Cancelled,
    Expired,
}

impl From<ReservationState> for ReservationStatus {
    fn from(state: ReservationState) -> Self {
        match state {
            ReservationState::Reserved => Self::Reserved,
            ReservationState::Confirmed => Self::Confirmed,
            ReservationState::Cancelled => Self::Cancelled,
            ReservationState::Expired => Self::Expired,
        }
    }
}

async fn get_reservation(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService>,
    PathParam(id): PathParam<u64>,
) -> Result<Json<ReservationResponse>, ApiError> {
    let reservation = inventory.reservation(&actor, id).await?;

    Ok(Json(ReservationResponse {
        id: reservation.id,
        product: reservation.product,
        quantity: reservation.quantity,
        status: reservation.state.into(),
    }))
}

async fn confirm(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, ApiError> {
    inventory.confirm(&actor, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryService>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, ApiError> {
    inventory.cancel(&actor, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
