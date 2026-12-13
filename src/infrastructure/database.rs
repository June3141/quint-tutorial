use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

/// 接続プールを作り、マイグレーションを当てる
pub async fn connect(database_url: &str) -> Result<PgPool, sqlx::Error> {
    // 既定の 30 秒待ちでは、DB が落ちている間リクエストが長く止まる。早めに 500 を返す
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(3))
        .connect(database_url)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}
