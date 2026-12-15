use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header, request::Parts},
};

use crate::{ApiError, AppState};
use stock_reservation_domain::user::User;
use stock_reservation_services::ports::{InventoryReader, InventoryUnitOfWork, UserRepository};
use stock_reservation_services::users::UserService;

/// `Authorization: Bearer <token>` で識別した利用者。ハンドラの引数に置くと、トークンがなければ 401 で止まる
pub struct CurrentUser(pub User);

impl<I, R, U> FromRequestParts<AppState<I, R, U>> for CurrentUser
where
    I: InventoryUnitOfWork,
    R: InventoryReader,
    U: UserRepository,
{
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState<I, R, U>,
    ) -> Result<Self, ApiError> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split_once(' '))
            // 認証方式の名前は大文字と小文字を区別しない (RFC 7235)
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token)
            .ok_or(ApiError::Unauthorized)?;

        UserService::from_ref(state)
            .authenticate(token)
            .await?
            .map(Self)
            .ok_or(ApiError::Unauthorized)
    }
}
