use tracing_subscriber::EnvFilter;

/// ログの出力を設定する。RUST_LOG があればそちらを使う
pub fn init() {
    // TraceLayer はリクエストを DEBUG で記録するので、既定で tower_http だけ DEBUG まで出す
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=debug")),
        )
        .init();
}
