use thiserror::Error;

/// 利用者 ID。空の ID と、NUL 文字を含む ID は作れない
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserId(String);

impl UserId {
    pub fn parse(id: String) -> Result<Self, UserError> {
        // NUL 文字は PostgreSQL の文字列に保存できず、通すと入力の誤りが保存先の失敗 (500) になる
        if id.is_empty() || id.contains('\0') {
            return Err(UserError::InvalidUserId);
        }
        Ok(Self(id))
    }

    /// 保存済みの値から組み立てる。保存前に `parse` を通った値であることに頼る
    pub fn restore(id: String) -> Self {
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// トークンの有効期間 (秒)。登録・再発行のたびに、その時点から数え直す。
/// 変えるときは、既存の利用者に期限を付けたマイグレーションの値は変えない (過去の時点の決まりなので)
pub const TOKEN_TTL: u64 = 90 * 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    Member,
}

impl Role {
    pub fn from_admin_flag(admin: bool) -> Self {
        if admin { Self::Admin } else { Self::Member }
    }

    pub fn is_admin(self) -> bool {
        self == Self::Admin
    }
}

/// 認証済みの利用者。トークンから引いたものだけがこれになる
#[derive(Debug, Clone)]
pub struct User {
    pub id: UserId,
    pub role: Role,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum UserError {
    #[error("user id must not be empty or contain NUL")]
    InvalidUserId,
    #[error("user already exists")]
    AlreadyExists,
    #[error("user not found")]
    NotFound,
    #[error("you cannot delete yourself")]
    CannotDeleteSelf,
    #[error("the last admin cannot be deleted")]
    LastAdmin,
}
