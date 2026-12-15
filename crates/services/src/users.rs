use super::ServiceError;
use super::ports::{Deletion, IssuedToken, RepositoryError, UserRepository};
use stock_reservation_domain::user::{Role, TOKEN_TTL, User, UserError, UserId};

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
    /// DB にはハッシュしかないので、失くしたら再発行する
    pub async fn register(
        &self,
        actor: &User,
        id: String,
        role: Role,
    ) -> Result<IssuedToken, ServiceError> {
        require_admin(actor)?;
        self.insert(id, role).await
    }

    /// 認証を通さずに管理者を作る。利用者が 1 人もいない DB で、最初の管理者を作るために使う。
    /// HTTP からは呼ばないこと。DB に接続できる運用者だけが使える入口 (サーバーの create-admin) に限る
    pub async fn create_admin(&self, id: String) -> Result<IssuedToken, ServiceError> {
        self.insert(id, Role::Admin).await
    }

    async fn insert(&self, id: String, role: Role) -> Result<IssuedToken, ServiceError> {
        let id = UserId::parse(id)?;
        match self.users.register(&id, role, TOKEN_TTL).await {
            Err(RepositoryError::Conflict) => Err(UserError::AlreadyExists.into()),
            result => Ok(result?),
        }
    }

    /// 本人か管理者が再発行できる。トークンを失くした本人は自分では呼べないので、管理者が代わりに発行する
    pub async fn reissue_token(
        &self,
        actor: &User,
        id: String,
    ) -> Result<IssuedToken, ServiceError> {
        let id = UserId::parse(id)?;
        if actor.id != id {
            require_admin(actor)?;
        }

        self.users
            .reissue_token(&id, TOKEN_TTL)
            .await?
            .ok_or(UserError::NotFound.into())
    }

    /// 削除した利用者の取り置きは残り、期限が来れば販売可能数に戻る。
    /// 自分を消せると、最後の管理者が消えて誰も利用者を登録できなくなる
    pub async fn delete(&self, actor: &User, id: String) -> Result<(), ServiceError> {
        require_admin(actor)?;
        let id = UserId::parse(id)?;
        if actor.id == id {
            return Err(UserError::CannotDeleteSelf.into());
        }

        match self.users.delete(&id).await? {
            Deletion::Deleted => Ok(()),
            Deletion::NotFound => Err(UserError::NotFound.into()),
            Deletion::LastAdmin => Err(UserError::LastAdmin.into()),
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
