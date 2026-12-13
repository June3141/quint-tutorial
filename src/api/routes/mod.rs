//! 経路を話題ごとに分ける。経路を足すときは、ここにファイルを足して `api::router` で merge する
pub mod health;
pub mod products;
pub mod reservations;
pub mod users;
