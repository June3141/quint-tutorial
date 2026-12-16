//! サービスが外の世界に求める口。実装は infrastructure が持ち、サービスは trait だけを見る。
//! 戻り値の Future に `Send` を付けるのは、axum のハンドラがスレッドをまたいで実行されるため
use std::error::Error;
use std::future::Future;

use thiserror::Error;

use stock_reservation_domain::inventory::{Inventory, Reservation};
use stock_reservation_domain::user::{Role, User, UserId};

/// 保存先の失敗。サービスが区別する必要のあるものだけを種類にし、残りは中身を問わず包む
#[derive(Debug, Error)]
pub enum RepositoryError {
    #[error("already exists")]
    Conflict,
    /// ロックを待ちきれなかった。保存先は動いているので、やり直せば通りうる
    #[error("timed out waiting for a lock")]
    Busy,
    #[error(transparent)]
    Unavailable(Box<dyn Error + Send + Sync>),
}

/// ロックを取った商品の在庫と、ロックを取った後に読んだ現在時刻
#[derive(Debug)]
pub struct LockedInventory {
    pub inventory: Inventory,
    pub now: u64,
}

/// 在庫の読み書きを 1 つのトランザクションとして始める
pub trait InventoryUnitOfWork: Clone + Send + Sync + 'static {
    type Tx: InventoryTx;

    fn begin(&self) -> impl Future<Output = Result<Self::Tx, RepositoryError>> + Send;
}

/// 1 つのトランザクションの中での在庫の読み書き。`commit` せずに捨てると、書いた内容は取り消される
pub trait InventoryTx: Send {
    /// 商品をロックしてから、在庫と取り置きを読む。同じ商品への操作はここで直列化される。
    /// 時刻はロックを取った後のものを返すこと。ロックを待つ間に期限が過ぎても古い時刻で確定でき、
    /// 期限切れとして他の人に渡った在庫を二重に使う。
    /// 取り置きは、期限内のものと `target` を含んでいればよい。読む量の都合で、それ以外は省いてよい
    fn lock(
        &mut self,
        product: &str,
        target: Option<u64>,
    ) -> impl Future<Output = Result<LockedInventory, RepositoryError>> + Send;

    /// 商品の行のロックだけを取り、何も読まない。ロックを取る順番だけを決めたいときに使う。
    /// 行がない (一度も入荷していない) 商品はロックできず、`false` を返す
    fn acquire(
        &mut self,
        product: &str,
    ) -> impl Future<Output = Result<bool, RepositoryError>> + Send;

    /// 取り置き用の `lock`。次の取り置き ID も割り当てる。拒否されても ID は戻らない
    fn lock_for_reserve(
        &mut self,
        product: &str,
    ) -> impl Future<Output = Result<LockedInventory, RepositoryError>> + Send;

    /// 入荷の前に商品を作り、`lock` でロックできるようにする。まだない商品の初めての入荷が重なると、片方が消えるため
    fn ensure_product(
        &mut self,
        product: &str,
    ) -> impl Future<Output = Result<(), RepositoryError>> + Send;

    /// 取り置きの商品を引く。取り置きの商品は変わらないので、ロックの前に読んでよい
    fn product_of(
        &mut self,
        id: u64,
    ) -> impl Future<Output = Result<Option<String>, RepositoryError>> + Send;

    fn save_stock(
        &mut self,
        inventory: &Inventory,
        product: &str,
    ) -> impl Future<Output = Result<(), RepositoryError>> + Send;

    /// ID が使用済みなら失敗させ、既存の取り置きを上書きしない
    fn insert_reservation(
        &mut self,
        inventory: &Inventory,
        id: u64,
    ) -> impl Future<Output = Result<(), RepositoryError>> + Send;

    fn update_reservation_status(
        &mut self,
        inventory: &Inventory,
        id: u64,
    ) -> impl Future<Output = Result<(), RepositoryError>> + Send;

    /// 取り置きの持ち主を、その利用者の削除と直列になるようロックし、削除されていないかを返す。
    /// 削除されていれば書いた取り置きをコミットしないこと。ロックを取らずに確かめると、確かめてから
    /// コミットするまでに削除が割り込み、削除が取り消した後の取り置きが残る (spec/concurrency/user_deletion.qnt)
    fn lock_owner(
        &mut self,
        owner: &UserId,
    ) -> impl Future<Output = Result<bool, RepositoryError>> + Send;

    fn commit(self) -> impl Future<Output = Result<(), RepositoryError>> + Send;
}

/// ある時点の在庫と取り置きと、その時点の時刻
#[derive(Debug)]
pub struct InventorySnapshot {
    pub inventory: Inventory,
    pub now: u64,
}

/// 在庫の照会。ロックを取らないので、書く処理を待たず、書く処理も待たせない。
/// 取り置きは `InventoryTx::lock` と同じく、期限内のものと照会する取り置きを含んでいればよい。
/// 1 回の呼び出しで読むデータは、すべて同じ時点のものであること。
/// 在庫と取り置きを別の時点で読むと、間に入った確定の分だけ販売可能数がずれる
pub trait InventoryReader: Clone + Send + Sync + 'static {
    fn product(
        &self,
        product: &str,
    ) -> impl Future<Output = Result<InventorySnapshot, RepositoryError>> + Send;

    /// 取り置きの商品の在庫と取り置きを読む。取り置きがなければ `None`
    fn product_of_reservation(
        &self,
        id: u64,
    ) -> impl Future<Output = Result<Option<InventorySnapshot>, RepositoryError>> + Send;

    /// 持ち主が `owner` の取り置きを、`after` より後の ID から ID の順に `limit` 件まで読む
    fn reservations_of_owner(
        &self,
        owner: &UserId,
        after: Option<u64>,
        limit: usize,
    ) -> impl Future<Output = Result<OwnerReservations, RepositoryError>> + Send;
}

/// 持ち主の取り置きと、読んだ時点の時刻
#[derive(Debug)]
pub struct OwnerReservations {
    pub reservations: Vec<(u64, Reservation)>,
    pub now: u64,
}

/// 発行したトークンと、その期限 (秒)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedToken {
    pub token: String,
    pub expires_at: u64,
}

pub trait UserRepository: Clone + Send + Sync + 'static {
    /// 期限の過ぎたトークンや、削除済みの利用者のトークンでは見つからない
    fn find_by_token(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<Option<User>, RepositoryError>> + Send;

    /// 利用者を登録し、`ttl` 秒後に切れるトークンを発行する。同じ ID がすでにいれば `Conflict` で、既存の利用者は変えない
    fn register(
        &self,
        id: &UserId,
        role: Role,
        ttl: u64,
    ) -> impl Future<Output = Result<IssuedToken, RepositoryError>> + Send;

    /// 新しいトークンを発行し、古いトークンを使えなくする。利用者がいないか削除済みなら `None`
    fn reissue_token(
        &self,
        id: &UserId,
        ttl: u64,
    ) -> impl Future<Output = Result<Option<IssuedToken>, RepositoryError>> + Send;

    /// 削除済みにする。以後そのトークンでは認証できず、ID は再登録できない。
    /// 最後の管理者は消さない。確かめてから書くまで管理者の削除どうしを直列にし、
    /// 互いを同時に消して管理者がいなくなることを防ぐ (spec/concurrency/admin_removal.qnt)
    fn delete(&self, id: &UserId)
    -> impl Future<Output = Result<Deletion, RepositoryError>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deletion {
    Deleted,
    /// 利用者がいないか、削除済み
    NotFound,
    /// 消すと管理者がいなくなる
    LastAdmin,
}
