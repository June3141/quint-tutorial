use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use serde::{Deserialize, Serialize};

use crate::api::extract::{CurrentUser, JsonBody};
use crate::api::{ApiError, AppState};
use crate::domain::user::Role;
use crate::services::users::UserService;

pub fn router() -> Router<AppState> {
    Router::new().route("/users", post(register_user))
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

async fn register_user(
    CurrentUser(actor): CurrentUser,
    State(users): State<UserService>,
    JsonBody(request): JsonBody<RegisterUserRequest>,
) -> Result<(StatusCode, Json<RegisterUserResponse>), ApiError> {
    let token = users
        .register(&actor, request.id, Role::from_admin_flag(request.admin))
        .await?;

    Ok((StatusCode::CREATED, Json(RegisterUserResponse { token })))
}
