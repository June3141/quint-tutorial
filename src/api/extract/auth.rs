use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header, request::Parts},
};

use crate::api::ApiError;
use crate::domain::user::User;
use crate::services::users::UserService;

/// `Authorization: Bearer <token>` で識別した利用者。ハンドラの引数に置くと、トークンがなければ 401 で止まる
pub struct CurrentUser(pub User);

impl<S> FromRequestParts<S> for CurrentUser
where
    S: Send + Sync,
    UserService: FromRef<S>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;

        UserService::from_ref(state)
            .authenticate(token)
            .await?
            .map(Self)
            .ok_or(ApiError::Unauthorized)
    }
}
