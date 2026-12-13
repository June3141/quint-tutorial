use std::net::SocketAddr;

use thiserror::Error;

/// 環境変数から読む設定。起動時に一度だけ読み、足りなければ起動を止める
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("DATABASE_URL is not set (see .env.sample)")]
    MissingDatabaseUrl,
    #[error("BIND_ADDR is not a socket address: {0}")]
    InvalidBindAddr(String),
}

const DEFAULT_BIND_ADDR: &str = "0.0.0.0:3000";

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url =
            std::env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;
        let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| DEFAULT_BIND_ADDR.to_owned());
        let bind_addr = bind_addr
            .parse()
            .map_err(|_| ConfigError::InvalidBindAddr(bind_addr))?;

        Ok(Self {
            database_url,
            bind_addr,
        })
    }
}
