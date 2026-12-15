use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::domain::user::TOKEN_TTL;

use crate::client::{ADMIN, ALICE, BOB, app, reserve_as, restock, send, send_as};

#[sqlx::test]
async fn admin_registers_user_with_issued_token(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "carol" }))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let token = body["token"].as_str().expect("token is a string");
    assert!(
        token.len() >= 32,
        "token is too short to be unguessable: {token}"
    );

    let (status, body) = send_as(
        &app,
        Some(token),
        "POST",
        "/reservations",
        Some(json!({ "product": "apple", "quantity": 1 })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "registered user is authenticated: {body}"
    );

    // admin を指定しなければ一般利用者になる
    let (status, _) = send_as(
        &app,
        Some(token),
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn registered_admin_can_restock(pool: PgPool) {
    let app = app(pool).await;

    let (_, body) = send(
        &app,
        "POST",
        "/users",
        Some(json!({ "id": "dave", "admin": true })),
    )
    .await;
    let token = body["token"].as_str().expect("token is a string");

    let (status, body) = send_as(
        &app,
        Some(token),
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[sqlx::test]
async fn issued_tokens_differ(pool: PgPool) {
    let app = app(pool).await;

    let (_, carol) = send(&app, "POST", "/users", Some(json!({ "id": "carol" }))).await;
    let (_, dave) = send(&app, "POST", "/users", Some(json!({ "id": "dave" }))).await;
    assert_ne!(carol["token"], dave["token"]);
}

#[sqlx::test]
async fn only_admin_can_register_user(pool: PgPool) {
    let app = app(pool).await;

    let (status, _) = send_as(
        &app,
        Some(ALICE),
        "POST",
        "/users",
        Some(json!({ "id": "mallory", "admin": true })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

// 既存の利用者を上書きすると、その人のトークンが別人の手に渡る
#[sqlx::test]
async fn registering_existing_user_is_conflict_and_keeps_token(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "alice" }))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "UserExists");

    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn empty_user_id_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "InvalidUserId");
}

// PostgreSQL の文字列は NUL 文字を持てない。DB に渡すと 500 になるので、入力の誤りとして先に拒む
#[sqlx::test]
async fn user_id_with_nul_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    for (method, uri, body) in [
        ("POST", "/users", Some(json!({ "id": "dave\0" }))),
        ("POST", "/users/dave%00/token", None),
        ("DELETE", "/users/dave%00", None),
    ] {
        let (status, response) = send(&app, method, uri, body).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{method} {uri}: {response}"
        );
        assert_eq!(response["code"], "InvalidUserId", "{method} {uri}");
    }
}

#[sqlx::test]
async fn reissued_token_replaces_old_one(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send_as(&app, Some(ALICE), "POST", "/users/alice/token", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let token = body["token"].as_str().expect("token is a string");
    assert_ne!(token, ALICE);

    let (status, _) = send_as(&app, Some(token), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "old token still works");
}

// トークンを失くした本人は自分では再発行できないので、管理者が代わりに発行する
#[sqlx::test]
async fn admin_reissues_token_for_other_user(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users/alice/token", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let token = body["token"].as_str().expect("token is a string");

    let (status, _) = send_as(&app, Some(token), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn member_cannot_reissue_other_users_token(pool: PgPool) {
    let app = app(pool).await;

    let (status, _) = send_as(&app, Some(BOB), "POST", "/users/alice/token", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK, "alice's token was replaced");
}

#[sqlx::test]
async fn reissuing_unknown_user_is_not_found(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "POST", "/users/nobody/token", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "UserNotFound");
}

#[sqlx::test]
async fn deleted_user_cannot_authenticate(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "DELETE", "/users/alice", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = send(&app, "POST", "/users/alice/token", None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "deleted user got a token: {body}"
    );
    let (status, body) = send(&app, "DELETE", "/users/alice", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

// 同じ ID で登録し直せると、新しい人が前の人の取り置きを確定・取り消しできてしまう
#[sqlx::test]
async fn deleted_user_id_cannot_be_registered_again(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 1).await;
    reserve_as(&app, ALICE, 1).await;

    send(&app, "DELETE", "/users/alice", None).await;

    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "alice" }))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "UserExists");
}

#[sqlx::test]
async fn only_admin_can_delete_user(pool: PgPool) {
    let app = app(pool).await;

    let (status, _) = send_as(&app, Some(ALICE), "DELETE", "/users/bob", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send_as(&app, Some(BOB), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}

// 自分を消せると、最後の管理者が消えて誰も利用者を登録できなくなる
#[sqlx::test]
async fn admin_cannot_delete_self(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "DELETE", "/users/admin", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "CannotDeleteSelf");
    let (status, _) = send_as(&app, Some(ADMIN), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}

// spec/admin_removal.qnt の adminRemovalUnguarded のとおり、2 人の管理者が互いを同時に消すと、
// どちらも自分は消していないので通り、管理者が 0 人になる。0 人になると HTTP からは誰も登録できない
#[sqlx::test]
async fn admins_deleting_each_other_keep_one_admin(pool: PgPool) {
    let app = app(pool.clone()).await;
    let (_, body) = send(
        &app,
        "POST",
        "/users",
        Some(json!({ "id": "dave", "admin": true })),
    )
    .await;
    let dave = body["token"]
        .as_str()
        .expect("token is a string")
        .to_owned();

    // 両方の削除を書く手前で待たせてから同時に進め、確かめてから書くまでの間に割り込ませる
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id IN ('admin', 'dave') FOR UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();
    let mut deletes = tokio::task::JoinSet::new();
    for (token, target) in [(ADMIN.to_owned(), "dave"), (dave, "admin")] {
        let app = app.clone();
        deletes.spawn(async move {
            send_as(
                &app,
                Some(&token),
                "DELETE",
                &format!("/users/{target}"),
                None,
            )
            .await
        });
    }
    wait_until_waiting_on_lock(&pool, 2).await;
    holder.rollback().await.unwrap();

    let mut statuses: Vec<_> = deletes
        .join_all()
        .await
        .into_iter()
        .map(|(status, body)| (status, body["code"].clone()))
        .collect();
    statuses.sort_by_key(|(status, _)| *status);
    assert_eq!(
        statuses,
        [
            (StatusCode::NO_CONTENT, json!(null)),
            (StatusCode::CONFLICT, json!("LastAdmin")),
        ]
    );
    let (admins,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM users WHERE admin AND deleted_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(admins, 1);
}

// 取り置きを作るときの外部キーの確認は、持ち主の行に FOR KEY SHARE を取る。
// 管理者の行のロックがこれとぶつかると、管理者の誰かが取り置きを作っている間はどの削除も待たされる
#[sqlx::test]
async fn delete_does_not_wait_for_admins_reservation(pool: PgPool) {
    let app = app(pool.clone()).await;

    // 取り置きを作っている途中の管理者のトランザクションと同じロックを持ち続ける
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id = 'admin' FOR KEY SHARE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let response = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        send(&app, "DELETE", "/users/alice", None),
    )
    .await;
    holder.rollback().await.unwrap();

    let (status, body) = response.expect("the delete waited for the admin's reservation");
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

// 管理者の行のロックを持ったまま止まった取引があっても、削除は待ち続けない。
// 待ち続けると接続を持ったままになり、接続が尽きると無関係な照会や認証まで止まる
#[sqlx::test]
async fn delete_waiting_too_long_for_admin_lock_is_service_unavailable(pool: PgPool) {
    let app = app(pool.clone()).await;

    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id = 'admin' FOR NO KEY UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let response = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        send(&app, "DELETE", "/users/alice", None),
    )
    .await;
    holder.rollback().await.unwrap();

    let (status, body) = response.expect("the delete kept waiting for the lock");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "Busy", "{body}");
}

/// ロックを待っている文が count 個になるまで待つ。5 秒たっても揃わなければ失敗にする
async fn wait_until_waiting_on_lock(pool: &PgPool, count: i64) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let (waiting,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting >= count {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "only {waiting} queries waited for a lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

async fn db_now(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT extract(epoch FROM clock_timestamp())::bigint")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn set_token_expiry(pool: &PgPool, id: &str, seconds_from_now: i64) {
    sqlx::query(
        "UPDATE users SET token_expires_at = extract(epoch FROM clock_timestamp())::bigint + $2 WHERE id = $1",
    )
    .bind(id)
    .bind(seconds_from_now)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test]
async fn issued_token_expires_after_ttl(pool: PgPool) {
    let app = app(pool.clone()).await;

    let before = db_now(&pool).await;
    let (status, body) = send(&app, "POST", "/users", Some(json!({ "id": "carol" }))).await;
    let after = db_now(&pool).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let expires_at = body["expires_at"].as_i64().expect("expires_at is a number");
    let ttl = TOKEN_TTL as i64;
    assert!(
        (before + ttl..=after + ttl).contains(&expires_at),
        "expires_at {expires_at} is not {ttl} seconds after issue"
    );
}

#[sqlx::test]
async fn expired_token_is_unauthorized(pool: PgPool) {
    let app = app(pool.clone()).await;
    set_token_expiry(&pool, "alice", -1).await;

    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

// 期限の判定を狭めると、まだ使えるトークンを拒んでしまう
#[sqlx::test]
async fn token_works_until_expiry(pool: PgPool) {
    let app = app(pool.clone()).await;
    set_token_expiry(&pool, "alice", 5).await;

    let (status, _) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}

// 期限が切れた本人は自分では再発行できないので、管理者が発行し直す
#[sqlx::test]
async fn reissue_renews_expired_token(pool: PgPool) {
    let app = app(pool.clone()).await;
    set_token_expiry(&pool, "alice", -1).await;

    let (status, body) = send(&app, "POST", "/users/alice/token", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["expires_at"].as_i64().expect("expires_at is a number") > db_now(&pool).await);
    let token = body["token"].as_str().expect("token is a string");

    let (status, _) = send_as(&app, Some(token), "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
}
