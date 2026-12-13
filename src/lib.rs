//! 在庫取り置き API。依存の向きは api → services → (domain, infrastructure) で、
//! domain はどこにも依存しない。spec と MBT で照合するのは domain だけ
pub mod api;
pub mod config;
pub mod domain;
pub mod infrastructure;
pub mod services;
pub mod telemetry;
