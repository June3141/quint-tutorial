use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{
        FromRequest, FromRequestParts, Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::domain::inventory::{Inventory, InventoryError, Status};

async fn health() -> &'static str {
    "ok"
}

pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/inventory", get(get_inventory))
        .route("/inventory/restock", post(restock))
        .route("/reservations", post(reserve))
        .route("/reservations/{id}", get(get_reservation))
        .route("/reservations/{id}/confirm", post(confirm))
        .route("/reservations/{id}/cancel", post(cancel))
        .with_state(SharedInventory::default())
}

impl IntoResponse for InventoryError {
    fn into_response(self) -> Response {
        let status = match self {
            InventoryError::AvailableShortage { .. } => StatusCode::CONFLICT,
            InventoryError::InvalidQuantity => StatusCode::BAD_REQUEST,
            InventoryError::NotFound { .. } => StatusCode::NOT_FOUND,
            InventoryError::NotReserved { .. } => StatusCode::CONFLICT,
            InventoryError::StockLimitExceeded { .. } => StatusCode::CONFLICT,
        };

        (
            status,
            Json(json!({
                "error": self.to_string()
            })),
        )
            .into_response()
    }
}

// axum の既定の拒否は plain text なので、ドメインエラーと同じ {"error": ...} にそろえる
#[derive(FromRequest)]
#[from_request(via(Json), rejection(RejectionBody))]
struct JsonBody<T>(T);

#[derive(FromRequestParts)]
#[from_request(via(Path), rejection(RejectionBody))]
struct PathParam<T>(T);

struct RejectionBody {
    status: StatusCode,
    message: String,
}

impl From<JsonRejection> for RejectionBody {
    fn from(rejection: JsonRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<PathRejection> for RejectionBody {
    fn from(rejection: PathRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl IntoResponse for RejectionBody {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

type SharedInventory = Arc<Mutex<Inventory>>;

#[derive(Serialize)]
struct InventoryResponse {
    stock: u64,
    available: u64,
}

async fn get_inventory(State(inventory): State<SharedInventory>) -> Json<InventoryResponse> {
    let inventory = inventory.lock().unwrap();

    Json(InventoryResponse {
        stock: inventory.stock(),
        available: inventory.available(),
    })
}

#[derive(Deserialize)]
struct RestockRequest {
    quantity: u64,
}

async fn restock(
    State(inventory): State<SharedInventory>,
    JsonBody(request): JsonBody<RestockRequest>,
) -> Result<StatusCode, InventoryError> {
    let mut inventory = inventory.lock().unwrap();

    inventory.restock(request.quantity)?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ReserveRequest {
    quantity: u64,
}

#[derive(Serialize)]
struct ReserveResponse {
    id: u64,
}

async fn reserve(
    State(inventory): State<SharedInventory>,
    JsonBody(request): JsonBody<ReserveRequest>,
) -> Result<(StatusCode, Json<ReserveResponse>), InventoryError> {
    let mut inventory = inventory.lock().unwrap();

    let id = inventory.reserve(request.quantity)?;

    Ok((StatusCode::CREATED, Json(ReserveResponse { id })))
}

#[derive(Serialize)]
struct ReservationResponse {
    id: u64,
    quantity: u64,
    status: ReservationStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ReservationStatus {
    Reserved,
    Confirmed,
    Cancelled,
}

impl From<Status> for ReservationStatus {
    fn from(status: Status) -> Self {
        match status {
            Status::Reserved => Self::Reserved,
            Status::Confirmed => Self::Confirmed,
            Status::Cancelled => Self::Cancelled,
        }
    }
}

async fn get_reservation(
    State(inventory): State<SharedInventory>,
    PathParam(id): PathParam<u64>,
) -> Result<Json<ReservationResponse>, InventoryError> {
    let inventory = inventory.lock().unwrap();

    let reservation = inventory
        .reservations()
        .get(&id)
        .ok_or(InventoryError::NotFound { id })?;

    Ok(Json(ReservationResponse {
        id,
        quantity: reservation.quantity,
        status: reservation.status.into(),
    }))
}

async fn confirm(
    State(inventory): State<SharedInventory>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, InventoryError> {
    let mut inventory = inventory.lock().unwrap();

    inventory.confirm(id)?;

    Ok(StatusCode::NO_CONTENT)
}

async fn cancel(
    State(inventory): State<SharedInventory>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, InventoryError> {
    let mut inventory = inventory.lock().unwrap();

    inventory.cancel(id)?;

    Ok(StatusCode::NO_CONTENT)
}
