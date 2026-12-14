use super::reservation::Status;

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum InventoryError {
    #[error("insufficient available stock: requested {requested}, available {available}")]
    AvailableShortage { requested: u64, available: u64 },
    #[error("quantity must be greater than 0")]
    InvalidQuantity,
    #[error("reservation {id} not found")]
    NotFound { id: u64 },
    #[error("reservation {id} is not reserved (current status: {status:?})")]
    NotReserved { id: u64, status: Status },
    #[error("stock would exceed the limit: stock {stock}, requested {requested}")]
    StockLimitExceeded { stock: u64, requested: u64 },
    #[error("reservation {id} has expired")]
    Expired { id: u64 },
}
