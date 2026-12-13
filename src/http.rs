use axum::{
    Json, Router,
    extract::{
        FromRequest, FromRequestParts, Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::{StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};

use crate::db;
use crate::domain::inventory::{Inventory, InventoryError, Reservation, Status};

async fn health() -> &'static str {
    "ok"
}

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/users", post(register_user))
        .route("/products/{product}", get(get_product))
        .route("/products/{product}/restock", post(restock))
        .route("/reservations", post(reserve))
        .route("/reservations/batch", post(reserve_batch))
        .route("/reservations/{id}", get(get_reservation))
        .route("/reservations/{id}/confirm", post(confirm))
        .route("/reservations/{id}/cancel", post(cancel))
        .with_state(pool)
}

impl IntoResponse for InventoryError {
    fn into_response(self) -> Response {
        // code は spec の Outcome と同じ名前にする。変えるとクライアントと spec の対応が切れる
        let (status, code) = match self {
            InventoryError::AvailableShortage { .. } => (StatusCode::CONFLICT, "AvailableShortage"),
            InventoryError::InvalidQuantity => (StatusCode::BAD_REQUEST, "InvalidQuantity"),
            InventoryError::NotFound { .. } => (StatusCode::NOT_FOUND, "NotFound"),
            InventoryError::NotReserved { .. } => (StatusCode::CONFLICT, "NotReserved"),
            InventoryError::StockLimitExceeded { .. } => {
                (StatusCode::CONFLICT, "StockLimitExceeded")
            }
            InventoryError::Expired { .. } => (StatusCode::CONFLICT, "Expired"),
        };

        coded_error(status, code, self.to_string())
    }
}

/// 拒否の本文。`code` はクライアントが分岐に使う固定の名前、`error` は人が読む説明
fn coded_error(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "code": code, "error": message.into() })),
    )
        .into_response()
}

/// まとめての取り置きで、1 回に書ける商品の数。超えると 1 つのリクエストが多数の行のロックを長く持ち、他の取り置きを止められる
pub const MAX_BATCH_ITEMS: usize = 100;

enum ApiError {
    Inventory(InventoryError),
    TooManyItems,
    InvalidUserId,
    UserExists,
    Database(sqlx::Error),
    Unauthorized,
    Forbidden,
}

impl From<InventoryError> for ApiError {
    fn from(error: InventoryError) -> Self {
        Self::Inventory(error)
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Inventory(error) => error.into_response(),
            Self::TooManyItems => coded_error(
                StatusCode::BAD_REQUEST,
                "TooManyItems",
                format!("at most {MAX_BATCH_ITEMS} items can be reserved at once"),
            ),
            Self::InvalidUserId => coded_error(
                StatusCode::BAD_REQUEST,
                "InvalidUserId",
                "user id must not be empty",
            ),
            Self::UserExists => {
                coded_error(StatusCode::CONFLICT, "UserExists", "user already exists")
            }
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Bearer")],
                Json(json!({ "error": "missing or invalid token" })),
            )
                .into_response(),
            Self::Forbidden => (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "only admins can do this" })),
            )
                .into_response(),
            // 接続先や SQL が漏れないよう、詳細はログにだけ出す
            Self::Database(error) => {
                tracing::error!(%error, "database error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "internal server error" })),
                )
                    .into_response()
            }
        }
    }
}

/// `Authorization: Bearer <token>` で識別した利用者。ハンドラの引数に置くと、トークンがなければ 401 で止まる
struct User {
    id: String,
    admin: bool,
}

impl FromRequestParts<PgPool> for User {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, pool: &PgPool) -> Result<Self, ApiError> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        let (id, admin) = db::find_user(pool, token)
            .await?
            .ok_or(ApiError::Unauthorized)?;

        Ok(Self { id, admin })
    }
}

impl User {
    fn require_admin(&self) -> Result<(), ApiError> {
        if self.admin {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

// axum の既定の拒否は plain text なので、ドメインエラーと同じ {"error": ...} にそろえる
#[derive(FromRequest)]
#[from_request(via(Json), rejection(RejectionBody))]
struct JsonBody<T>(T);

#[derive(FromRequestParts)]
#[from_request(via(Path), rejection(RejectionBody))]
struct PathParam<T>(T);

struct RejectionBody {
    status: StatusCode,
    message: String,
}

impl From<JsonRejection> for RejectionBody {
    fn from(rejection: JsonRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<PathRejection> for RejectionBody {
    fn from(rejection: PathRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl IntoResponse for RejectionBody {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

#[derive(Serialize)]
struct ProductResponse {
    stock: u64,
    available: u64,
}

// 入荷したことのない商品も 404 にせず、在庫 0 として返す。spec が在庫のない商品を在庫 0 と扱うのに合わせる
async fn get_product(
    _user: User,
    State(pool): State<PgPool>,
    PathParam(product): PathParam<String>,
) -> Result<Json<ProductResponse>, ApiError> {
    let mut tx = pool.begin().await?;
    let (inventory, now) = db::load(&mut tx, &product).await?;

    Ok(Json(ProductResponse {
        stock: inventory.stock_of(&product),
        available: inventory.available(&product, now),
    }))
}

#[derive(Deserialize)]
struct RegisterUserRequest {
    id: String,
    #[serde(default)]
    admin: bool,
}

#[derive(Serialize)]
struct RegisterUserResponse {
    token: String,
}

/// トークンは登録時の応答でだけ返す。DB にはハッシュしかないので、失くしたら登録し直すしかない
async fn register_user(
    user: User,
    State(pool): State<PgPool>,
    JsonBody(request): JsonBody<RegisterUserRequest>,
) -> Result<(StatusCode, Json<RegisterUserResponse>), ApiError> {
    user.require_admin()?;
    if request.id.is_empty() {
        return Err(ApiError::InvalidUserId);
    }

    let token = db::insert_user(&pool, &request.id, request.admin)
        .await?
        .ok_or(ApiError::UserExists)?;

    Ok((StatusCode::CREATED, Json(RegisterUserResponse { token })))
}

#[derive(Deserialize)]
struct RestockRequest {
    quantity: u64,
}

async fn restock(
    user: User,
    State(pool): State<PgPool>,
    PathParam(product): PathParam<String>,
    JsonBody(request): JsonBody<RestockRequest>,
) -> Result<StatusCode, ApiError> {
    user.require_admin()?;

    let mut tx = pool.begin().await?;
    db::ensure_product(&mut tx, &product).await?;
    let (mut inventory, _) = db::load(&mut tx, &product).await?;

    inventory.restock(&product, request.quantity)?;

    db::save_stock(&mut tx, &inventory, &product).await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ReserveRequest {
    product: String,
    quantity: u64,
}

#[derive(Serialize)]
struct ReserveResponse {
    id: u64,
}

async fn reserve(
    user: User,
    State(pool): State<PgPool>,
    JsonBody(request): JsonBody<ReserveRequest>,
) -> Result<(StatusCode, Json<ReserveResponse>), ApiError> {
    let mut tx = pool.begin().await?;
    let id = reserve_in(&mut tx, &user.id, &request).await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(ReserveResponse { id })))
}

async fn reserve_in(
    conn: &mut PgConnection,
    user: &str,
    request: &ReserveRequest,
) -> Result<u64, ApiError> {
    let (mut inventory, now) = db::load_for_reserve(conn, &request.product).await?;
    let id = inventory.reserve(user, &request.product, request.quantity, now)?;
    db::insert_reservation(conn, &inventory, id).await?;
    Ok(id)
}

#[derive(Deserialize)]
struct BatchReserveRequest {
    items: Vec<ReserveRequest>,
}

#[derive(Serialize)]
struct BatchReserveResponse {
    ids: Vec<u64>,
}

/// 1 つのトランザクションで順に取り置く。どれかが拒否されたら、コミットせずに全部取り消す
async fn reserve_batch(
    user: User,
    State(pool): State<PgPool>,
    JsonBody(request): JsonBody<BatchReserveRequest>,
) -> Result<(StatusCode, Json<BatchReserveResponse>), ApiError> {
    if request.items.is_empty() {
        return Err(InventoryError::InvalidQuantity.into());
    }
    if request.items.len() > MAX_BATCH_ITEMS {
        return Err(ApiError::TooManyItems);
    }

    let mut tx = pool.begin().await?;
    // spec/lock_order.qnt のとおり、商品の名前の順に先にロックを取る。
    // 書かれた順に取ると、逆の順番で書いたリクエストと互いのロックを待ってデッドロックする
    let mut products: Vec<&str> = request
        .items
        .iter()
        .map(|item| item.product.as_str())
        .collect();
    products.sort_unstable();
    products.dedup();
    for product in products {
        db::load(&mut tx, product).await?;
    }

    let mut ids = Vec::with_capacity(request.items.len());
    for item in &request.items {
        ids.push(reserve_in(&mut tx, &user.id, item).await?);
    }
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(BatchReserveResponse { ids })))
}

#[derive(Serialize)]
struct ReservationResponse {
    id: u64,
    product: String,
    quantity: u64,
    status: ReservationStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ReservationStatus {
    Reserved,
    Confirmed,
    Cancelled,
    Expired,
}

impl ReservationStatus {
    // 期限切れはドメインの状態ではなく、照会した時刻で決まる見え方
    fn of(reservation: &Reservation, now: u64) -> Self {
        match reservation.status {
            Status::Reserved if !reservation.is_active(now) => Self::Expired,
            Status::Reserved => Self::Reserved,
            Status::Confirmed => Self::Confirmed,
            Status::Cancelled => Self::Cancelled,
        }
    }
}

async fn get_reservation(
    user: User,
    State(pool): State<PgPool>,
    PathParam(id): PathParam<u64>,
) -> Result<Json<ReservationResponse>, ApiError> {
    let mut tx = pool.begin().await?;
    let (inventory, now) = load_reservation_product(&mut tx, id).await?;

    let reservation = inventory.reservation(&user.id, id)?;

    Ok(Json(ReservationResponse {
        id,
        product: reservation.product.clone(),
        quantity: reservation.quantity,
        status: ReservationStatus::of(reservation, now),
    }))
}

async fn confirm(
    user: User,
    State(pool): State<PgPool>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, ApiError> {
    let mut tx = pool.begin().await?;
    let (mut inventory, now) = load_reservation_product(&mut tx, id).await?;

    inventory.confirm(&user.id, id, now)?;

    let product = &inventory.reservations()[&id].product;
    db::save_stock(&mut tx, &inventory, product).await?;
    db::update_reservation_status(&mut tx, &inventory, id).await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn cancel(
    user: User,
    State(pool): State<PgPool>,
    PathParam(id): PathParam<u64>,
) -> Result<StatusCode, ApiError> {
    let mut tx = pool.begin().await?;
    let (mut inventory, now) = load_reservation_product(&mut tx, id).await?;

    inventory.cancel(&user.id, id, now)?;

    db::update_reservation_status(&mut tx, &inventory, id).await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// 取り置きの商品の行をロックして、その商品の在庫と取り置きを読む。取り置きがなければ、持ち主の確認と同じ NotFound を返す
async fn load_reservation_product(
    conn: &mut PgConnection,
    id: u64,
) -> Result<(Inventory, u64), ApiError> {
    let product = db::product_of(conn, id)
        .await?
        .ok_or(InventoryError::NotFound { id })?;
    Ok(db::load(conn, &product).await?)
}
