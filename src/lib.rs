//! 在庫取り置き API のサーバー。層ごとのクレートを組み立てる。
//! 依存の向きは http → services → domain と、infrastructure → services → domain で、
//! 各クレートの Cargo.toml に書いた依存しか使えないので、向きはコンパイラが守る
pub mod config;
pub mod telemetry;

pub use stock_reservation_domain as domain;
pub use stock_reservation_http as http;
pub use stock_reservation_infrastructure as infrastructure;
pub use stock_reservation_services as services;

use axum::Router;
use sqlx::PgPool;

use http::AppState;
use infrastructure::postgres::{PgInventoryReader, PgInventoryUnitOfWork, PgUserRepository};
use services::inventory::{InventoryCommands, InventoryQueries};
use services::users::UserService;

/// PostgreSQL の実装をつないだアプリを組み立てる。層の実装を選ぶのはここだけ
pub fn app(pool: PgPool) -> Router {
    http::router(AppState::new(
        InventoryCommands::new(PgInventoryUnitOfWork::new(pool.clone())),
        InventoryQueries::new(PgInventoryReader::new(pool.clone())),
        UserService::new(PgUserRepository::new(pool)),
    ))
}
