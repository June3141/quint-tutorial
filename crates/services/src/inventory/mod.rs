//! 在庫のユースケース。在庫を変える操作 (commands) と照会 (queries) で、保存先の口を分ける。
//! 照会は書く処理のロックを待たない
mod commands;
mod queries;

use crate::ServiceError;
pub use commands::{InventoryCommands, MAX_BATCH_ITEMS, ReservationRequest};

/// 商品名を保存先に渡せるか確かめる。NUL 文字は PostgreSQL の文字列に保存できず、
/// 通すと入力の誤りが保存先の失敗 (500) になる。商品名を受ける操作はすべて最初にこれを通す
fn check_product(product: &str) -> Result<(), ServiceError> {
    if product.contains('\0') {
        return Err(ServiceError::InvalidProduct);
    }
    Ok(())
}

pub use queries::{
    DEFAULT_PAGE_SIZE, InventoryQueries, MAX_PAGE_SIZE, ProductStock, ReservationPage,
    ReservationState, ReservationView,
};
