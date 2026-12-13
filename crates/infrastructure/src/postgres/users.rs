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
        let row = sqlx::query_file!("sql/find_user_by_token.sql", token)
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?;

        Ok(row.map(|row| User {
            id: UserId::restore(row.id),
            role: Role::from_admin_flag(row.admin),
        }))
    }

    async fn register(&self, id: &UserId, role: Role) -> Result<String, RepositoryError> {
        sqlx::query_file_scalar!("sql/register_user.sql", id.as_str(), role.is_admin())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?
            .ok_or(RepositoryError::Conflict)
    }

    async fn reissue_token(&self, id: &UserId) -> Result<Option<String>, RepositoryError> {
        sqlx::query_file_scalar!("sql/reissue_token.sql", id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)
    }

    async fn delete(&self, id: &UserId) -> Result<bool, RepositoryError> {
        let result = sqlx::query_file!("sql/delete_user.sql", id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(result.rows_affected() == 1)
    }
}
