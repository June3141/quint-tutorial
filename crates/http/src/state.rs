use axum::extract::FromRef;

use stock_reservation_services::inventory::{InventoryCommands, InventoryQueries};
use stock_reservation_services::ports::{InventoryReader, InventoryUnitOfWork, UserRepository};
use stock_reservation_services::users::UserService;

// 保存先の型を引数にして、api が infrastructure を名指ししないようにする。組み立ては lib.rs の `app` が行う。
// I は在庫を変える操作、R は照会の保存先
#[derive(Clone)]
pub struct AppState<I, R, U> {
    commands: InventoryCommands<I>,
    queries: InventoryQueries<R>,
    users: UserService<U>,
}

impl<I: InventoryUnitOfWork, R: InventoryReader, U: UserRepository> AppState<I, R, U> {
    pub fn new(
        commands: InventoryCommands<I>,
        queries: InventoryQueries<R>,
        users: UserService<U>,
    ) -> Self {
        Self {
            commands,
            queries,
            users,
        }
    }
}

impl<I: Clone, R, U> FromRef<AppState<I, R, U>> for InventoryCommands<I> {
    fn from_ref(state: &AppState<I, R, U>) -> Self {
        state.commands.clone()
    }
}

impl<I, R: Clone, U> FromRef<AppState<I, R, U>> for InventoryQueries<R> {
    fn from_ref(state: &AppState<I, R, U>) -> Self {
        state.queries.clone()
    }
}

impl<I, R, U: Clone> FromRef<AppState<I, R, U>> for UserService<U> {
    fn from_ref(state: &AppState<I, R, U>) -> Self {
        state.users.clone()
    }
}
