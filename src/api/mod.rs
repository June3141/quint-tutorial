//! API 層。HTTP のリクエストをユースケースの呼び出しに変え、結果を JSON と状態コードに戻す。
//! 規則の判断はしない。経路は話題ごとに `routes` の下へ分ける
mod error;
mod extract;
mod routes;
mod state;

use axum::Router;

pub use error::ApiError;
pub use state::AppState;

pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(routes::health::router())
        .merge(routes::users::router())
        .merge(routes::products::router())
        .merge(routes::reservations::router())
        .with_state(state)
}
