mod inventory;
mod inventory_reader;
mod users;

pub use inventory::{PgInventoryTx, PgInventoryUnitOfWork};
pub use inventory_reader::PgInventoryReader;
pub use users::PgUserRepository;

use stock_reservation_services::ports::RepositoryError;

// sqlx のエラーはこの層の外に出さない。サービスは中身を問わず「保存先の失敗」として扱う
fn unavailable(error: sqlx::Error) -> RepositoryError {
    RepositoryError::Unavailable(Box::new(error))
}
