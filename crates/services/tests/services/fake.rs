//! サービスのテスト用の、メモリ上の保存先。トランザクションは状態の写しで表し、commit で書き戻す。
//! ロックは持たないので、並行に動かすテストには使えない。並行性は API テストで本物の PostgreSQL に任せる
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use stock_reservation_domain::inventory::{Inventory, Reservation};
use stock_reservation_domain::user::{Role, User, UserId};
use stock_reservation_services::ports::{
    Deletion, InventoryReader, InventorySnapshot, InventoryTx, InventoryUnitOfWork, IssuedToken,
    LockedInventory, OwnerReservations, RepositoryError, UserRepository,
};

#[derive(Clone, Default)]
struct Store {
    stock: BTreeMap<String, u64>,
    reservations: BTreeMap<u64, Reservation>,
    next_id: u64,
}

#[derive(Clone, Default)]
pub struct FakeInventory {
    store: Arc<Mutex<Store>>,
    now: Arc<AtomicU64>,
}

impl FakeInventory {
    pub fn advance(&self, seconds: u64) {
        self.now.fetch_add(seconds, Ordering::SeqCst);
    }

    pub fn reservation_count(&self) -> usize {
        self.store.lock().unwrap().reservations.len()
    }

    /// コミット済みの在庫と取り置き。MBT で spec の状態と比べる
    pub fn committed(&self) -> (BTreeMap<String, u64>, BTreeMap<u64, Reservation>) {
        let store = self.store.lock().unwrap();
        (store.stock.clone(), store.reservations.clone())
    }

    /// 何もない状態と時刻 0 に戻す。MBT が操作列ごとに使う
    pub fn reset(&self) {
        *self.store.lock().unwrap() = Store::default();
        self.now.store(0, Ordering::SeqCst);
    }
}

impl InventoryUnitOfWork for FakeInventory {
    type Tx = FakeTx;

    async fn begin(&self) -> Result<FakeTx, RepositoryError> {
        Ok(FakeTx {
            working: self.store.lock().unwrap().clone(),
            committed: self.store.clone(),
            now: self.now.load(Ordering::SeqCst),
        })
    }
}

pub struct FakeTx {
    working: Store,
    committed: Arc<Mutex<Store>>,
    now: u64,
}

impl FakeTx {
    fn locked(&self, product: &str, next_id: u64) -> LockedInventory {
        let stock = self
            .working
            .stock
            .get_key_value(product)
            .map(|(product, stock)| (product.clone(), *stock))
            .into_iter()
            .collect();
        let reservations = self
            .working
            .reservations
            .iter()
            .filter(|(_, reservation)| reservation.product == product)
            .map(|(id, reservation)| (*id, reservation.clone()))
            .collect();
        LockedInventory {
            inventory: Inventory::restore(stock, reservations, next_id),
            now: self.now,
        }
    }
}

impl InventoryTx for FakeTx {
    async fn lock(
        &mut self,
        product: &str,
        _target: Option<u64>,
    ) -> Result<LockedInventory, RepositoryError> {
        Ok(self.locked(product, 0))
    }

    async fn acquire(&mut self, product: &str) -> Result<bool, RepositoryError> {
        Ok(self.working.stock.contains_key(product))
    }

    async fn lock_for_reserve(
        &mut self,
        product: &str,
    ) -> Result<LockedInventory, RepositoryError> {
        let next_id = self.working.next_id;
        self.working.next_id += 1;
        Ok(self.locked(product, next_id))
    }

    async fn ensure_product(&mut self, product: &str) -> Result<(), RepositoryError> {
        self.working.stock.entry(product.to_owned()).or_insert(0);
        Ok(())
    }

    async fn product_of(&mut self, id: u64) -> Result<Option<String>, RepositoryError> {
        Ok(self
            .working
            .reservations
            .get(&id)
            .map(|reservation| reservation.product.clone()))
    }

    async fn save_stock(
        &mut self,
        inventory: &Inventory,
        product: &str,
    ) -> Result<(), RepositoryError> {
        self.working
            .stock
            .insert(product.to_owned(), inventory.stock_of(product));
        Ok(())
    }

    async fn insert_reservation(
        &mut self,
        inventory: &Inventory,
        id: u64,
    ) -> Result<(), RepositoryError> {
        let reservation = inventory.reservations()[&id].clone();
        if self.working.reservations.insert(id, reservation).is_some() {
            return Err(RepositoryError::Unavailable(
                "reservation id is used".into(),
            ));
        }
        Ok(())
    }

    async fn update_reservation_status(
        &mut self,
        inventory: &Inventory,
        id: u64,
    ) -> Result<(), RepositoryError> {
        let status = inventory.reservations()[&id].status;
        self.working.reservations.get_mut(&id).unwrap().status = status;
        Ok(())
    }

    // 利用者を持たないので、持ち主はいつも削除されていない
    async fn lock_owner(&mut self, _owner: &UserId) -> Result<bool, RepositoryError> {
        Ok(true)
    }

    async fn commit(self) -> Result<(), RepositoryError> {
        *self.committed.lock().unwrap() = self.working;
        Ok(())
    }
}

impl InventoryReader for FakeInventory {
    async fn product(&self, product: &str) -> Result<InventorySnapshot, RepositoryError> {
        Ok(self.snapshot(product))
    }

    async fn product_of_reservation(
        &self,
        id: u64,
    ) -> Result<Option<InventorySnapshot>, RepositoryError> {
        let product = self
            .store
            .lock()
            .unwrap()
            .reservations
            .get(&id)
            .map(|reservation| reservation.product.clone());
        Ok(product.map(|product| self.snapshot(&product)))
    }

    async fn reservations_of_owner(
        &self,
        owner: &UserId,
        after: Option<u64>,
        limit: usize,
    ) -> Result<OwnerReservations, RepositoryError> {
        let store = self.store.lock().unwrap();
        let reservations = store
            .reservations
            .iter()
            .filter(|(id, reservation)| {
                &reservation.owner == owner && after.is_none_or(|after| **id > after)
            })
            .take(limit)
            .map(|(id, reservation)| (*id, reservation.clone()))
            .collect();
        Ok(OwnerReservations {
            reservations,
            now: self.now.load(Ordering::SeqCst),
        })
    }
}

impl FakeInventory {
    fn snapshot(&self, product: &str) -> InventorySnapshot {
        let store = self.store.lock().unwrap();
        let stock = store
            .stock
            .get_key_value(product)
            .map(|(product, stock)| (product.clone(), *stock))
            .into_iter()
            .collect();
        let reservations = store
            .reservations
            .iter()
            .filter(|(_, reservation)| reservation.product == product)
            .map(|(id, reservation)| (*id, reservation.clone()))
            .collect();
        InventorySnapshot {
            inventory: Inventory::restore(stock, reservations, 0),
            now: self.now.load(Ordering::SeqCst),
        }
    }
}

#[derive(Clone, Default)]
pub struct FakeUsers {
    by_token: Arc<Mutex<BTreeMap<String, User>>>,
    deleted: Arc<Mutex<Vec<UserId>>>,
}

impl UserRepository for FakeUsers {
    async fn find_by_token(&self, token: &str) -> Result<Option<User>, RepositoryError> {
        Ok(self.by_token.lock().unwrap().get(token).cloned())
    }

    async fn register(
        &self,
        id: &UserId,
        role: Role,
        ttl: u64,
    ) -> Result<IssuedToken, RepositoryError> {
        let mut by_token = self.by_token.lock().unwrap();
        if by_token.values().any(|user| &user.id == id) || self.deleted.lock().unwrap().contains(id)
        {
            return Err(RepositoryError::Conflict);
        }
        let token = format!("token-{}", id.as_str());
        by_token.insert(
            token.clone(),
            User {
                id: id.clone(),
                role,
            },
        );
        Ok(IssuedToken {
            token,
            expires_at: ttl,
        })
    }

    async fn reissue_token(
        &self,
        id: &UserId,
        ttl: u64,
    ) -> Result<Option<IssuedToken>, RepositoryError> {
        let mut by_token = self.by_token.lock().unwrap();
        let Some(old) = by_token
            .iter()
            .find(|(_, user)| &user.id == id)
            .map(|(token, _)| token.clone())
        else {
            return Ok(None);
        };
        let user = by_token.remove(&old).unwrap();
        let token = format!("{old}-reissued");
        by_token.insert(token.clone(), user);
        Ok(Some(IssuedToken {
            token,
            expires_at: ttl,
        }))
    }

    async fn delete(&self, id: &UserId) -> Result<Deletion, RepositoryError> {
        let mut by_token = self.by_token.lock().unwrap();
        let mut admins = by_token.values().filter(|user| user.role.is_admin());
        if admins.next().is_some_and(|admin| &admin.id == id) && admins.next().is_none() {
            return Ok(Deletion::LastAdmin);
        }
        let before = by_token.len();
        by_token.retain(|_, user| &user.id != id);
        let deleted = by_token.len() < before;
        if deleted {
            self.deleted.lock().unwrap().push(id.clone());
        }
        Ok(if deleted {
            Deletion::Deleted
        } else {
            Deletion::NotFound
        })
    }
}
