use axum::extract::FromRef;
use sqlx::PgPool;

use crate::services::inventory::InventoryService;
use crate::services::users::UserService;

/// ハンドラが受け取る共有状態。ハンドラは `State<InventoryService>` のように、必要なサービスだけを引く
#[derive(Clone)]
pub struct AppState {
    inventory: InventoryService,
    users: UserService,
}

impl AppState {
    pub fn new(pool: PgPool) -> Self {
        Self {
            inventory: InventoryService::new(pool.clone()),
            users: UserService::new(pool),
        }
    }
}

impl FromRef<AppState> for InventoryService {
    fn from_ref(state: &AppState) -> Self {
        state.inventory.clone()
    }
}

impl FromRef<AppState> for UserService {
    fn from_ref(state: &AppState) -> Self {
        state.users.clone()
    }
}
