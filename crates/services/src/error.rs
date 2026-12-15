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
