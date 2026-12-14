use sqlx::PgPool;

use super::unavailable;
use stock_reservation_domain::user::{Role, User, UserId};
use stock_reservation_services::ports::{IssuedToken, RepositoryError, UserRepository};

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
        let row = sqlx::query_file!("sql/find_user_by_token.sql", token)
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;

        Ok(row.map(|row| User {
            id: UserId::restore(row.id),
            role: Role::from_admin_flag(row.admin),
        }))
    }

    async fn register(
        &self,
        id: &UserId,
        role: Role,
        ttl: u64,
    ) -> Result<IssuedToken, RepositoryError> {
        let row = sqlx::query_file!(
            "sql/register_user.sql",
            id.as_str(),
            role.is_admin(),
            ttl as i64
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .ok_or(RepositoryError::Conflict)?;
        Ok(IssuedToken {
            token: row.token,
            expires_at: row.expires_at as u64,
        })
    }

    async fn reissue_token(
        &self,
        id: &UserId,
        ttl: u64,
    ) -> Result<Option<IssuedToken>, RepositoryError> {
        let row = sqlx::query_file!("sql/reissue_token.sql", id.as_str(), ttl as i64)
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(row.map(|row| IssuedToken {
            token: row.token,
            expires_at: row.expires_at as u64,
        }))
    }

    async fn delete(&self, id: &UserId) -> Result<bool, RepositoryError> {
        let result = sqlx::query_file!("sql/delete_user.sql", id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(result.rows_affected() == 1)
    }
}
