use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use serde::{Deserialize, Serialize};

use crate::extract::{CurrentUser, JsonBody};
use crate::{ApiError, AppState};
use stock_reservation_domain::user::Role;
use stock_reservation_services::ports::{InventoryUnitOfWork, UserRepository};
use stock_reservation_services::users::UserService;

pub fn router<I: InventoryUnitOfWork, U: UserRepository>() -> Router<AppState<I, U>> {
    Router::new().route("/users", post(register_user::<U>))
}

#[derive(Deserialize)]
struct RegisterUserRequest {
    id: String,
    #[serde(default)]
    admin: bool,
}

#[derive(Serialize)]
struct RegisterUserResponse {
    token: String,
}

async fn register_user<U: UserRepository>(
    CurrentUser(actor): CurrentUser,
    State(users): State<UserService<U>>,
    JsonBody(request): JsonBody<RegisterUserRequest>,
) -> Result<(StatusCode, Json<RegisterUserResponse>), ApiError> {
    let token = users
        .register(&actor, request.id, Role::from_admin_flag(request.admin))
        .await?;

    Ok((StatusCode::CREATED, Json(RegisterUserResponse { token })))
}
