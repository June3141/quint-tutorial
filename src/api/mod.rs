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
