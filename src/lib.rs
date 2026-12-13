//! 在庫取り置き API。依存の向きは api → services → domain と、infrastructure → services → domain で、
//! domain はどこにも依存しない。spec と MBT で照合するのは domain だけ
pub mod api;
pub mod config;
pub mod domain;
pub mod infrastructure;
pub mod services;
pub mod telemetry;

use axum::Router;
use sqlx::PgPool;

use api::AppState;
use infrastructure::postgres::{PgInventoryUnitOfWork, PgUserRepository};
use services::inventory::InventoryService;
use services::users::UserService;

/// PostgreSQL の実装をつないだアプリを組み立てる。層の実装を選ぶのはここだけ
pub fn app(pool: PgPool) -> Router {
    api::router(AppState::new(
        InventoryService::new(PgInventoryUnitOfWork::new(pool.clone())),
        UserService::new(PgUserRepository::new(pool)),
    ))
}
