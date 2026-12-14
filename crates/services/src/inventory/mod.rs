//! 在庫のユースケース。在庫を変える操作 (commands) と照会 (queries) で、保存先の口を分ける。
//! 照会は書く処理のロックを待たない
mod commands;
mod queries;

pub use commands::{InventoryCommands, MAX_BATCH_ITEMS, ReservationRequest};
pub use queries::{
    DEFAULT_PAGE_SIZE, InventoryQueries, MAX_PAGE_SIZE, ProductStock, ReservationPage,
    ReservationState, ReservationView,
};
