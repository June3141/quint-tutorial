use thiserror::Error;

use crate::domain::inventory::InventoryError;
use crate::domain::user::UserError;

/// ユースケースが返す失敗。HTTP の状態コードへの対応は api 層が決める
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
    #[error("database error")]
    Database(#[from] sqlx::Error),
}
