use std::process::ExitCode;

use stock_reservation_api::config::Config;
use stock_reservation_api::infrastructure::database;
use stock_reservation_api::telemetry;
use tower_http::trace::TraceLayer;

const USAGE: &str = "usage: stock-reservation-api [create-admin <id>]";

enum Command {
    Serve,
    CreateAdmin(String),
}

fn parse_args() -> Option<Command> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => Some(Command::Serve),
        [command, id] if command == "create-admin" => Some(Command::CreateAdmin(id.clone())),
        _ => None,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    telemetry::init();

    let Some(command) = parse_args() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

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

    let Command::CreateAdmin(id) = command else {
        return serve(config, pool).await;
    };
    match stock_reservation_api::create_admin(pool, id).await {
        Ok(issued) => {
            println!("token: {}", issued.token);
            println!("expires_at: {}", issued.expires_at);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("failed to create the admin: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(config: Config, pool: sqlx::PgPool) -> ExitCode {
    let listener = match tokio::net::TcpListener::bind(config.bind_addr).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("failed to bind {}: {error}", config.bind_addr);
            return ExitCode::FAILURE;
        }
    };
    tracing::info!("listening on {}", config.bind_addr);

    let app = stock_reservation_api::app(pool).layer(TraceLayer::new_for_http());
    if let Err(error) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        eprintln!("server error: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Ctrl+C か SIGTERM を待つ。届いたら新しい接続を受けず、処理中のリクエストが終わってから止まる。
/// 待たずに止めると、コミット前のトランザクションが切れて、クライアントには成否が分からない
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "failed to listen for Ctrl+C");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "failed to listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutting down");
}
