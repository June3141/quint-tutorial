//! サービス層。1 つのユースケースを 1 つのトランザクションにまとめ、
//! リポジトリで読み書きし、判断はドメインに任せる。HTTP の形はここでは扱わない
pub mod error;
pub mod inventory;
pub mod users;

pub use error::ServiceError;
