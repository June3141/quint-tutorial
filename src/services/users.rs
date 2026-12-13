use sqlx::PgPool;

use super::ServiceError;
use crate::domain::user::{Role, User, UserError, UserId};
use crate::infrastructure::repositories::UserRepository;

#[derive(Clone)]
pub struct UserService {
    pool: PgPool,
}

impl UserService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// トークンに当たる利用者を引く。見つからなければ `None`
    pub async fn authenticate(&self, token: &str) -> Result<Option<User>, ServiceError> {
        Ok(UserRepository::new(&self.pool).find_by_token(token).await?)
    }

    /// 管理者だけが利用者を登録できる。トークンは登録時の戻り値でだけ渡す。
    /// DB にはハッシュしかないので、失くしたら登録し直すしかない
    pub async fn register(
        &self,
        actor: &User,
        id: String,
        role: Role,
    ) -> Result<String, ServiceError> {
        require_admin(actor)?;
        let id = UserId::parse(id)?;

        UserRepository::new(&self.pool)
            .insert(&id, role)
            .await?
            .ok_or(UserError::AlreadyExists.into())
    }
}

pub(super) fn require_admin(actor: &User) -> Result<(), ServiceError> {
    if actor.role.is_admin() {
        Ok(())
    } else {
        Err(ServiceError::Forbidden)
    }
}
