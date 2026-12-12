use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use stock_reservation_api::http;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    // TraceLayer はリクエストを DEBUG で記録するので、既定で tower_http だけ DEBUG まで出す。RUST_LOG があればそちらを使う
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=debug")),
        )
        .init();

    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL is not set (see .env.sample)");
        std::process::exit(1);
    };

    // 既定の 30 秒待ちでは、DB が落ちている間リクエストが長く止まる。早めに 500 を返す
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(3))
        .connect(&database_url)
        .await
        .unwrap_or_else(|error| {
            eprintln!("failed to connect to the database: {error}");
            std::process::exit(1);
        });

    sqlx::migrate!().run(&pool).await.unwrap_or_else(|error| {
        eprintln!("failed to run migrations: {error}");
        std::process::exit(1);
    });

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    tracing::info!("listening on {}", listener.local_addr().unwrap());

    axum::serve(
        listener,
        http::router(pool).layer(TraceLayer::new_for_http()),
    )
    .await
    .unwrap();
}
