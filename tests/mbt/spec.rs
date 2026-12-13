use std::collections::BTreeMap;

use serde::Deserialize;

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

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub owner: String,
    pub product: String,
    pub quantity: u64,
    pub status: Status,
    pub expires_at: u64,
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub stock: BTreeMap<String, u64>,
    pub reservations: BTreeMap<u64, Reservation>,
    pub next_id: u64,
    pub outcome: Outcome,
    pub now: u64,
}
