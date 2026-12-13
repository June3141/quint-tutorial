use super::ServiceError;
use super::ports::{RepositoryError, UserRepository};
use stock_reservation_domain::user::{Role, User, UserError, UserId};

#[derive(Clone)]
pub struct UserService<R> {
    users: R,
}

impl<R: UserRepository> UserService<R> {
    pub fn new(users: R) -> Self {
        Self { users }
    }

    pub async fn authenticate(&self, token: &str) -> Result<Option<User>, ServiceError> {
        Ok(self.users.find_by_token(token).await?)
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

        match self.users.register(&id, role).await {
            Err(RepositoryError::Conflict) => Err(UserError::AlreadyExists.into()),
            result => Ok(result?),
        }
    }
}

pub(super) fn require_admin(actor: &User) -> Result<(), ServiceError> {
    if actor.role.is_admin() {
        Ok(())
    } else {
        Err(ServiceError::Forbidden)
    }
}
