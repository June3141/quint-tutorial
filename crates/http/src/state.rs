use axum::extract::FromRef;

use stock_reservation_services::inventory::InventoryService;
use stock_reservation_services::ports::{InventoryUnitOfWork, UserRepository};
use stock_reservation_services::users::UserService;

// 保存先の型を引数にして、api が infrastructure を名指ししないようにする。組み立ては lib.rs の `app` が行う
#[derive(Clone)]
pub struct AppState<I, U> {
    inventory: InventoryService<I>,
    users: UserService<U>,
}

impl<I: InventoryUnitOfWork, U: UserRepository> AppState<I, U> {
    pub fn new(inventory: InventoryService<I>, users: UserService<U>) -> Self {
        Self { inventory, users }
    }
}

impl<I: Clone, U> FromRef<AppState<I, U>> for InventoryService<I> {
    fn from_ref(state: &AppState<I, U>) -> Self {
        state.inventory.clone()
    }
}

impl<I, U: Clone> FromRef<AppState<I, U>> for UserService<U> {
    fn from_ref(state: &AppState<I, U>) -> Self {
        state.users.clone()
    }
}
