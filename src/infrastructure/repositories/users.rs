use sqlx::PgPool;

use crate::domain::user::{Role, User, UserId};

/// 利用者の読み書き。トークンは平文で持たず、SHA-256 だけを保存して照合も DB 側でハッシュして行う
pub struct UserRepository<'p> {
    pool: &'p PgPool,
}

impl<'p> UserRepository<'p> {
    pub fn new(pool: &'p PgPool) -> Self {
        Self { pool }
    }

    /// トークンから利用者 ID と管理者かどうかを引く。DB にはトークンの SHA-256 しかないので、照合も DB 側でハッシュして行う
    pub async fn find_by_token(&self, token: &str) -> Result<Option<User>, sqlx::Error> {
        let row: Option<(String, bool)> = sqlx::query_as(
            "SELECT id, admin FROM users WHERE token_hash = sha256(convert_to($1, 'UTF8'))",
        )
        .bind(token)
        .fetch_optional(self.pool)
        .await?;

        Ok(row.map(|(id, admin)| User {
            id: UserId::restore(id),
            role: Role::from_admin_flag(admin),
        }))
    }

    /// 利用者を登録し、発行したトークンを返す。同じ ID がすでにいれば何もせず `None` を返す。
    /// 上書きすると既存の利用者のトークンが入れ替わり、登録した人がその利用者になりすませる
    pub async fn insert(&self, id: &UserId, role: Role) -> Result<Option<String>, sqlx::Error> {
        // gen_random_uuid は暗号論的な乱数から作られる。2 つつなげて 244 ビットにする
        sqlx::query_scalar(
            "WITH issued AS (
                 SELECT replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '') AS token
             )
             INSERT INTO users (id, token_hash, admin)
             SELECT $1, sha256(convert_to(token, 'UTF8')), $2 FROM issued
             ON CONFLICT (id) DO NOTHING
             RETURNING (SELECT token FROM issued)",
        )
        .bind(id.as_str())
        .bind(role.is_admin())
        .fetch_optional(self.pool)
        .await
    }
}
