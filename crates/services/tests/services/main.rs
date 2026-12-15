//! ユースケースを、メモリ上の保存先で DB なしに確かめる。
//! 操作の結果は mbt.rs が spec と照合し、SQL とロックは API テストが確かめる。
//! ここは spec にない組み立て (権限、照会の形、利用者の管理) を見る
use stock_reservation_domain::inventory::{InventoryError, RESERVATION_TTL};
use stock_reservation_domain::user::{Role, User, UserError, UserId};
use stock_reservation_services::ServiceError;
use stock_reservation_services::inventory::{
    InventoryCommands, InventoryQueries, ProductStock, ReservationRequest,
};
use stock_reservation_services::users::UserService;

use fake::{FakeInventory, FakeUsers};

mod fake;
mod mbt;

fn user(id: &str, role: Role) -> User {
    User {
        id: UserId::parse(id.to_owned()).unwrap(),
        role,
    }
}

fn request(product: &str, quantity: u64) -> ReservationRequest {
    ReservationRequest {
        product: product.to_owned(),
        quantity,
    }
}

#[tokio::test]
async fn member_cannot_restock() {
    let store = FakeInventory::default();
    let service = InventoryCommands::new(store.clone());
    let queries = InventoryQueries::new(store);

    let result = service
        .restock(&user("alice", Role::Member), "apple", 1)
        .await;

    assert!(matches!(result, Err(ServiceError::Forbidden)), "{result:?}");
    assert_eq!(
        queries.product("apple").await.unwrap(),
        ProductStock {
            stock: 0,
            available: 0
        }
    );
}

// どれかが拒否されたら commit せず、先に取り置けた分も残さない
#[tokio::test]
async fn batch_leaves_nothing_when_one_item_is_short() {
    let store = FakeInventory::default();
    let service = InventoryCommands::new(store.clone());
    let queries = InventoryQueries::new(store.clone());
    let admin = user("admin", Role::Admin);
    service.restock(&admin, "apple", 1).await.unwrap();

    let result = service
        .reserve_batch(&admin, &[request("apple", 1), request("banana", 1)])
        .await;

    assert!(
        matches!(
            result,
            Err(ServiceError::Inventory(
                InventoryError::AvailableShortage { .. }
            ))
        ),
        "{result:?}"
    );
    assert_eq!(store.reservation_count(), 0);
    assert_eq!(queries.product("apple").await.unwrap().available, 1);
}

#[tokio::test]
async fn expired_reservation_cannot_be_confirmed() {
    let store = FakeInventory::default();
    let service = InventoryCommands::new(store.clone());
    let queries = InventoryQueries::new(store.clone());
    let admin = user("admin", Role::Admin);
    service.restock(&admin, "apple", 1).await.unwrap();
    let id = service.reserve(&admin, &request("apple", 1)).await.unwrap();

    store.advance(RESERVATION_TTL);

    let result = service.confirm(&admin, id).await;
    assert!(
        matches!(
            result,
            Err(ServiceError::Inventory(InventoryError::Expired { .. }))
        ),
        "{result:?}"
    );
    assert_eq!(queries.product("apple").await.unwrap().available, 1);
}

// 保存先の Conflict を、利用者の重複というドメインの言葉に写す
#[tokio::test]
async fn registering_existing_user_is_already_exists() {
    let service = UserService::new(FakeUsers::default());
    let admin = user("admin", Role::Admin);
    service
        .register(&admin, "carol".to_owned(), Role::Member)
        .await
        .unwrap();

    let result = service
        .register(&admin, "carol".to_owned(), Role::Member)
        .await;

    assert!(
        matches!(result, Err(ServiceError::User(UserError::AlreadyExists))),
        "{result:?}"
    );
}

#[tokio::test]
async fn registered_token_authenticates() {
    let service = UserService::new(FakeUsers::default());
    let token = service
        .register(
            &user("admin", Role::Admin),
            "carol".to_owned(),
            Role::Member,
        )
        .await
        .unwrap();

    let found = service.authenticate(&token.token).await.unwrap().unwrap();
    assert_eq!(found.id.as_str(), "carol");
    assert_eq!(found.role, Role::Member);
}
