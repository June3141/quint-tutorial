use std::time::Duration;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use stock_reservation_api::app as build_app;
use tower::ServiceExt;

pub const ADMIN: &str = "admin-token";
pub const ALICE: &str = "alice-token";
pub const BOB: &str = "bob-token";

/// 準備の補助関数が使う商品。リクエストのパスでは `/products/apple` と直接書く
pub const PRODUCT: &str = "apple";

/// 利用者を登録したアプリを作る。トークンは平文では保存せず、SHA-256 だけを持つ
pub async fn app(pool: PgPool) -> Router {
    sqlx::query(
        "INSERT INTO users (id, token_hash, admin, token_expires_at)
         SELECT id, sha256(convert_to(token, 'UTF8')), admin,
                extract(epoch FROM clock_timestamp())::bigint + 86400
         FROM (VALUES ('admin', $1, true), ('alice', $2, false), ('bob', $3, false))
             AS fixture (id, token, admin)",
    )
    .bind(ADMIN)
    .bind(ALICE)
    .bind(BOB)
    .execute(&pool)
    .await
    .unwrap();

    build_app(pool)
}

/// 管理者として送る。入荷も取り置きもできるので、認証が主題でないテストはこれを使う
pub async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    send_as(app, Some(ADMIN), method, uri, body).await
}

pub async fn send_as(
    app: &Router,
    token: Option<&str>,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request
        .body(match body {
            Some(body) => Body::from(body.to_string()),
            None => Body::empty(),
        })
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    (status, body)
}

/// 接続を先に開いておく。開いていないと、最初のリクエストが新しい接続を待つ他を
/// 追い越して終わってしまい、同時に送ったつもりのリクエストの間で割り込みが起きない
pub async fn warm_up(pool: &PgPool) {
    let mut connections = tokio::task::JoinSet::new();
    for _ in 0..5 {
        let pool = pool.clone();
        connections.spawn(async move { pool.acquire().await.unwrap() });
    }
    drop(connections.join_all().await);
}

/// 準備のための PRODUCT の入荷。管理者として送り、成功を前提にする。入荷そのものを確かめるテストでは使わない
pub async fn restock(app: &Router, quantity: u64) {
    let (status, body) = send(
        app,
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": quantity })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "restock {quantity}: {body}");
}

/// 準備のための PRODUCT の取り置き。管理者として送り、作った取り置きの ID を返す
pub async fn reserve(app: &Router, quantity: u64) -> u64 {
    reserve_as(app, ADMIN, quantity).await
}

pub async fn reserve_as(app: &Router, token: &str, quantity: u64) -> u64 {
    let (status, body) = send_as(
        app,
        Some(token),
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": quantity })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "reserve {quantity}: {body}");
    body["id"].as_u64().unwrap()
}

/// テーブルのロックを待っている文が現れるまで待つ。現れないまま 5 秒たったら失敗にする。
/// テストは並行に走るので、ほかのテストの DB で待っている文は数えない
pub async fn wait_until_blocked_on_lock(pool: &PgPool, table: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let (waiting,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (
                 SELECT 1 FROM pg_stat_activity
                 WHERE datname = current_database()
                   AND wait_event_type = 'Lock'
                   AND query LIKE '%FROM ' || $1 || '%'
             )",
        )
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no query waited for the lock on {table}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
