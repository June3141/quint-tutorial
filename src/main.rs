use std::process::ExitCode;

use stock_reservation_api::api::{self, AppState};
use stock_reservation_api::config::Config;
use stock_reservation_api::infrastructure::database;
use stock_reservation_api::telemetry;
use tower_http::trace::TraceLayer;

#[tokio::main]
async fn main() -> ExitCode {
    telemetry::init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

    let pool = match database::connect(&config.database_url).await {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("failed to prepare the database: {error}");
            return ExitCode::FAILURE;
        }
    };

    let listener = match tokio::net::TcpListener::bind(config.bind_addr).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("failed to bind {}: {error}", config.bind_addr);
            return ExitCode::FAILURE;
        }
    };
    tracing::info!("listening on {}", config.bind_addr);

    let app = api::router(AppState::new(pool)).layer(TraceLayer::new_for_http());
    if let Err(error) = axum::serve(listener, app).await {
        eprintln!("server error: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
