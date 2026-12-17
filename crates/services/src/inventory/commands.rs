use super::check_product;
use crate::ServiceError;
use crate::ports::{InventoryTx, InventoryUnitOfWork, LockedInventory};
use crate::users::require_admin;
use stock_reservation_domain::inventory::{Inventory, InventoryError};
use stock_reservation_domain::user::User;

/// まとめての取り置きで、1 回に書ける商品の数。超えると 1 つのリクエストが多数の行のロックを長く持ち、他の取り置きを止められる
pub const MAX_BATCH_ITEMS: usize = 100;

#[derive(Debug, Clone)]
pub struct ReservationRequest {
    pub product: String,
    pub quantity: u64,
}

/// 在庫を変える操作。商品の行をロックし、1 つの操作を 1 つのトランザクションにまとめる
#[derive(Clone)]
pub struct InventoryCommands<U> {
    unit_of_work: U,
}

impl<U: InventoryUnitOfWork> InventoryCommands<U> {
    pub fn new(unit_of_work: U) -> Self {
        Self { unit_of_work }
    }

    pub async fn restock(
        &self,
        actor: &User,
        product: &str,
        quantity: u64,
    ) -> Result<(), ServiceError> {
        require_admin(actor)?;
        check_product(product)?;

        let mut tx = self.unit_of_work.begin().await?;
        tx.ensure_product(product).await?;
        let mut locked = tx.lock(product, None).await?;

        locked.inventory.restock(product, quantity)?;

        tx.save_stock(&locked.inventory, product).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn reserve(
        &self,
        actor: &User,
        request: &ReservationRequest,
    ) -> Result<u64, ServiceError> {
        check_product(&request.product)?;
        let mut tx = self.unit_of_work.begin().await?;
        let id = reserve_in(&mut tx, actor, request).await?;
        ensure_owner(&mut tx, actor).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// 1 つのトランザクションで順に取り置く。どれかが拒否されたら、コミットせずに全部取り消す
    pub async fn reserve_batch(
        &self,
        actor: &User,
        requests: &[ReservationRequest],
    ) -> Result<Vec<u64>, ServiceError> {
        // 数量の誤りは、在庫を見る前に拒む。ロックの段階の拒否より後に回すと、
        // 同じ誤りでもほかの品目の在庫しだいで理由が変わる
        if requests.is_empty() || requests.iter().any(|request| request.quantity == 0) {
            return Err(InventoryError::InvalidQuantity.into());
        }
        if requests.len() > MAX_BATCH_ITEMS {
            return Err(ServiceError::TooManyItems {
                max: MAX_BATCH_ITEMS,
            });
        }
        for request in requests {
            check_product(&request.product)?;
        }

        let mut tx = self.unit_of_work.begin().await?;
        // spec/concurrency/lock_order.qnt のとおり、商品の名前の順に先にロックを取る。
        // 書かれた順に取ると、逆の順番で書いたリクエストと互いのロックを待ってデッドロックする。
        // 行のない商品はここで拒否する。素通りすると取り置くときにロックを取り直し、
        // その間に初めての入荷が行を作ると名前の順が崩れてデッドロックする
        let mut products: Vec<&str> = requests.iter().map(|r| r.product.as_str()).collect();
        products.sort_unstable();
        products.dedup();
        for product in products {
            if !tx.acquire(product).await? {
                return Err(reject_unstocked(actor, requests, product).into());
            }
        }

        let mut ids = Vec::with_capacity(requests.len());
        for request in requests {
            ids.push(reserve_in(&mut tx, actor, request).await?);
        }
        ensure_owner(&mut tx, actor).await?;
        tx.commit().await?;
        Ok(ids)
    }

    pub async fn confirm(&self, actor: &User, id: u64) -> Result<(), ServiceError> {
        let mut tx = self.unit_of_work.begin().await?;
        let mut locked = lock_reservation_product(&mut tx, id).await?;

        locked.inventory.confirm(&actor.id, id, locked.now)?;

        let product = &locked.inventory.reservations()[&id].product;
        tx.save_stock(&locked.inventory, product).await?;
        tx.update_reservation_status(&locked.inventory, id).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn cancel(&self, actor: &User, id: u64) -> Result<(), ServiceError> {
        let mut tx = self.unit_of_work.begin().await?;
        let mut locked = lock_reservation_product(&mut tx, id).await?;

        locked.inventory.cancel(&actor.id, id, locked.now)?;

        tx.update_reservation_status(&locked.inventory, id).await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn reserve_in(
    tx: &mut impl InventoryTx,
    actor: &User,
    request: &ReservationRequest,
) -> Result<u64, ServiceError> {
    let mut locked = tx.lock_for_reserve(&request.product).await?;
    let id = locked
        .inventory
        .reserve(&actor.id, &request.product, request.quantity, locked.now)?;
    tx.insert_reservation(&locked.inventory, id).await?;
    Ok(id)
}

/// 商品のロックの後に取る。削除は商品をロックしないので、この順なら削除と互いを待たない
async fn ensure_owner(tx: &mut impl InventoryTx, actor: &User) -> Result<(), ServiceError> {
    if tx.lock_owner(&actor.id).await? {
        Ok(())
    } else {
        Err(ServiceError::Unauthorized)
    }
}

/// 一度も入荷していない商品の取り置きを、在庫のない状態としてドメインに拒否させる。
/// 拒否の理由 (数量の誤りか販売可能数の不足か) はドメインが決める
fn reject_unstocked(
    actor: &User,
    requests: &[ReservationRequest],
    product: &str,
) -> InventoryError {
    let request = requests
        .iter()
        .find(|request| request.product == product)
        .expect("product comes from the requests");
    Inventory::default()
        .reserve(&actor.id, product, request.quantity, 0)
        .expect_err("nothing can be reserved without stock")
}

/// 取り置きの商品の行をロックして読む。取り置きがなければ、持ち主の確認と同じ NotFound を返す
async fn lock_reservation_product(
    tx: &mut impl InventoryTx,
    id: u64,
) -> Result<LockedInventory, ServiceError> {
    let product = tx
        .product_of(id)
        .await?
        .ok_or(InventoryError::NotFound { id })?;
    Ok(tx.lock(&product, Some(id)).await?)
}
