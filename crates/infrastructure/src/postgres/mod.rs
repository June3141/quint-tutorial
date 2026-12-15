mod inventory;
mod inventory_reader;
mod users;

pub use inventory::{PgInventoryTx, PgInventoryUnitOfWork};
pub use inventory_reader::PgInventoryReader;
pub use users::PgUserRepository;

use sqlx::PgConnection;
use stock_reservation_services::ports::RepositoryError;

/// 行のロックを待つ上限。ロックを持ったまま止まった取引があると、待つ側は接続を持ったまま待ち続け、
/// 接続が尽きると無関係な照会や認証まで止まる。同じ行への操作は数ミリ秒で終わるので、普段は届かない
const LOCK_TIMEOUT: &str = "5s";

/// 行をロックするトランザクションは、始めにこれを通す。超えたら `RepositoryError::Busy` になる
async fn set_lock_timeout(conn: &mut PgConnection) -> Result<(), RepositoryError> {
    sqlx::query_file_scalar!("sql/set_lock_timeout.sql", LOCK_TIMEOUT)
        .fetch_one(conn)
        .await
        .map_err(unavailable)?;
    Ok(())
}

// sqlx のエラーはこの層の外に出さない。サービスは、ロックの待ちきれなさだけを区別し、ほかは「保存先の失敗」として扱う
fn unavailable(error: sqlx::Error) -> RepositoryError {
    // 55P03 (lock_not_available) は lock_timeout を超えたとき
    if let sqlx::Error::Database(db) = &error
        && db.code().as_deref() == Some("55P03")
    {
        return RepositoryError::Busy;
    }
    RepositoryError::Unavailable(Box::new(error))
}
