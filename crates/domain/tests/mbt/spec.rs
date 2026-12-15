use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::IgnoredAny;
use stock_reservation_domain::inventory::InventoryError;

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(tag = "tag")]
pub enum Status {
    Cancelled,
    Confirmed,
    Reserved,
}

#[derive(Deserialize, Debug, PartialEq, Eq, Clone, Default)]
#[serde(tag = "tag")]
pub enum Outcome {
    #[default]
    Ok,
    InvalidQuantity,
    NotFound,
    NotReserved,
    AvailableShortage,
    StockLimitExceeded,
    Expired,
}

impl Outcome {
    /// 操作の結果を spec の outcome にする。戻り値を捨てると、状態を変えない拒否どうし
    /// (NotFound と NotReserved など) を区別できない
    pub fn of<T>(result: &Result<T, InventoryError>) -> Self {
        match result {
            Ok(_) => Self::Ok,
            Err(InventoryError::InvalidQuantity) => Self::InvalidQuantity,
            Err(InventoryError::NotFound { .. }) => Self::NotFound,
            Err(InventoryError::NotReserved { .. }) => Self::NotReserved,
            Err(InventoryError::AvailableShortage { .. }) => Self::AvailableShortage,
            Err(InventoryError::StockLimitExceeded { .. }) => Self::StockLimitExceeded,
            Err(InventoryError::Expired { .. }) => Self::Expired,
        }
    }
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub owner: String,
    pub product: String,
    pub quantity: u64,
    pub status: Status,
    pub expires_at: u64,
}

// spec の変数はすべてここで受ける。知らない変数を黙って捨てると、spec に足した変数が比べられないまま MBT が通る
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inventory {
    pub stock: BTreeMap<String, u64>,
    pub reservations: BTreeMap<u64, Reservation>,
    pub next_id: u64,
    pub outcome: Outcome,
    pub now: u64,
    /// invariant の検査専用で、Rust 実装は持たない。受けるだけで比べない
    pub restocked: IgnoredAny,
}
