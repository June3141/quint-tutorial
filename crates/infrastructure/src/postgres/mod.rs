mod inventory;
mod inventory_reader;
mod users;

pub use inventory::{PgInventoryTx, PgInventoryUnitOfWork};
pub use inventory_reader::PgInventoryReader;
pub use users::PgUserRepository;

use stock_reservation_services::ports::RepositoryError;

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
