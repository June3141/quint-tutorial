use sqlx::PgPool;

use super::unavailable;
use stock_reservation_domain::user::{Role, User, UserId};
use stock_reservation_services::ports::{RepositoryError, UserRepository};

/// トークンは平文で持たず、SHA-256 だけを保存して照合も DB 側でハッシュして行う
#[derive(Clone)]
pub struct PgUserRepository {
    pool: PgPool,
}

impl PgUserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl UserRepository for PgUserRepository {
    async fn find_by_token(&self, token: &str) -> Result<Option<User>, RepositoryError> {
        let row: Option<(String, bool)> = sqlx::query_as(
            "SELECT id, admin FROM users WHERE token_hash = sha256(convert_to($1, 'UTF8'))",
        )
        .bind(token)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;

        Ok(row.map(|(id, admin)| User {
            id: UserId::restore(id),
            role: Role::from_admin_flag(admin),
        }))
    }

    // ON CONFLICT DO NOTHING で既存の利用者を上書きしない。上書きするとトークンが入れ替わり、なりすましになる
    async fn register(&self, id: &UserId, role: Role) -> Result<String, RepositoryError> {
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
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .ok_or(RepositoryError::Conflict)
    }
}
