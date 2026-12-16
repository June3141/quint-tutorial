use thiserror::Error;

use super::ports::RepositoryError;
use stock_reservation_domain::inventory::InventoryError;
use stock_reservation_domain::user::UserError;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error(transparent)]
    Inventory(#[from] InventoryError),
    #[error(transparent)]
    User(#[from] UserError),
    /// 認証した後、書く前に利用者が削除された
    #[error("missing or invalid token")]
    Unauthorized,
    #[error("only admins can do this")]
    Forbidden,
    #[error("at most {max} items can be reserved at once")]
    TooManyItems { max: usize },
    #[error("product name must not contain NUL")]
    InvalidProduct,
    #[error("page size must be between 1 and {max}")]
    InvalidPageSize { max: usize },
    #[error("repository error")]
    Repository(#[from] RepositoryError),
}
