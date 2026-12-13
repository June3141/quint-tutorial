use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::extract::{CurrentUser, JsonBody, PathParam};
use crate::{ApiError, AppState};
use stock_reservation_services::inventory::{
    InventoryCommands, InventoryQueries, ReservationRequest, ReservationState,
};
use stock_reservation_services::ports::{InventoryReader, InventoryUnitOfWork, UserRepository};

pub fn router<I: InventoryUnitOfWork, R: InventoryReader, U: UserRepository>()
-> Router<AppState<I, R, U>> {
    Router::new()
        .route("/reservations", post(reserve::<I>))
        .route("/reservations/batch", post(reserve_batch::<I>))
        .route("/reservations/{id}", get(get_reservation::<R>))
        .route("/reservations/{id}/confirm", post(confirm::<I>))
        .route("/reservations/{id}/cancel", post(cancel::<I>))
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

async fn reserve<I: InventoryUnitOfWork>(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryCommands<I>>,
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

async fn reserve_batch<I: InventoryUnitOfWork>(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryCommands<I>>,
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

async fn get_reservation<R: InventoryReader>(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryQueries<R>>,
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

async fn confirm<I: InventoryUnitOfWork>(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryCommands<I>>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, ApiError> {
    inventory.confirm(&actor, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel<I: InventoryUnitOfWork>(
    CurrentUser(actor): CurrentUser,
    State(inventory): State<InventoryCommands<I>>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, ApiError> {
    inventory.cancel(&actor, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
