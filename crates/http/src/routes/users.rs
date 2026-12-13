use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{delete, post},
};
use serde::{Deserialize, Serialize};

use crate::extract::{CurrentUser, JsonBody, PathParam};
use crate::{ApiError, AppState};
use stock_reservation_domain::user::Role;
use stock_reservation_services::ports::{
    InventoryReader, InventoryUnitOfWork, IssuedToken, UserRepository,
};
use stock_reservation_services::users::UserService;

pub fn router<I: InventoryUnitOfWork, R: InventoryReader, U: UserRepository>()
-> Router<AppState<I, R, U>> {
    Router::new()
        .route("/users", post(register_user::<U>))
        .route("/users/{id}", delete(delete_user::<U>))
        .route("/users/{id}/token", post(reissue_token::<U>))
}

#[derive(Deserialize)]
struct RegisterUserRequest {
    id: String,
    #[serde(default)]
    admin: bool,
}

#[derive(Serialize)]
struct TokenResponse {
    token: String,
    /// 期限 (UNIX 時刻の秒)。過ぎたら再発行する
    expires_at: u64,
}

impl From<IssuedToken> for TokenResponse {
    fn from(issued: IssuedToken) -> Self {
        Self {
            token: issued.token,
            expires_at: issued.expires_at,
        }
    }
}

async fn register_user<U: UserRepository>(
    CurrentUser(actor): CurrentUser,
    State(users): State<UserService<U>>,
    JsonBody(request): JsonBody<RegisterUserRequest>,
) -> Result<(StatusCode, Json<TokenResponse>), ApiError> {
    let token = users
        .register(&actor, request.id, Role::from_admin_flag(request.admin))
        .await?;

    Ok((StatusCode::CREATED, Json(TokenResponse::from(token))))
}

async fn reissue_token<U: UserRepository>(
    CurrentUser(actor): CurrentUser,
    State(users): State<UserService<U>>,
    PathParam(id): PathParam<String>,
) -> Result<Json<TokenResponse>, ApiError> {
    let token = users.reissue_token(&actor, id).await?;
    Ok(Json(TokenResponse::from(token)))
}

async fn delete_user<U: UserRepository>(
    CurrentUser(actor): CurrentUser,
    State(users): State<UserService<U>>,
    PathParam(id): PathParam<String>,
) -> Result<StatusCode, ApiError> {
    users.delete(&actor, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
