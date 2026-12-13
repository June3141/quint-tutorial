//! ハンドラの引数に置く取り出し口。失敗はどれも JSON の本文で返す
mod auth;
mod rejection;

pub use auth::CurrentUser;
pub use rejection::{JsonBody, PathParam};
