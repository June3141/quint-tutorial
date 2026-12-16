use std::time::Duration;

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::client::{PRODUCT, app, reserve, restock, send, wait_until_blocked_on_lock, warm_up};

// spec/concurrency/concurrent_operations.qnt の lastItemOversoldTest で示した「最後の 1 個の争奪」を、実装に同時リクエストで確かめる。
// 取り置きの読み書きの間に割り込まれると、複数のリクエストが成功して売り越す
#[sqlx::test]
async fn concurrent_reserves_for_last_item_succeed_only_once(pool: PgPool) {
    warm_up(&pool).await;
    let app = app(pool).await;
    restock(&app, 1).await;

    let mut requests = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let app = app.clone();
        requests.spawn(async move {
            send(
                &app,
                "POST",
                "/reservations",
                Some(json!({ "product": PRODUCT, "quantity": 1})),
            )
            .await
        });
    }
    let statuses: Vec<StatusCode> = requests
        .join_all()
        .await
        .into_iter()
        .map(|(status, _)| status)
        .collect();

    let created = statuses
        .iter()
        .filter(|s| **s == StatusCode::CREATED)
        .count();
    let conflicts = statuses
        .iter()
        .filter(|s| **s == StatusCode::CONFLICT)
        .count();
    assert_eq!((created, conflicts), (1, 9), "statuses: {statuses:?}");

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 1, "available": 0}));
}

// spec/concurrency/concurrent_operations.qnt の反例と同じく、確定と入荷を同時に走らせる。
// 読んでから在庫数を書き戻すまでに割り込まれると、どちらかの更新が上書きで消える
#[sqlx::test]
async fn concurrent_confirms_and_restocks_keep_every_update(pool: PgPool) {
    // 割り込みは読み書きの狭い隙間でしか起きないので、回数を増やして起きやすくする
    const PAIRS: u64 = 20;
    warm_up(&pool).await;
    let app = app(pool).await;
    restock(&app, PAIRS).await;
    for _ in 0..PAIRS {
        reserve(&app, 1).await;
    }

    let mut requests = tokio::task::JoinSet::new();
    for id in 0..PAIRS {
        let confirming = app.clone();
        requests.spawn(async move {
            send(
                &confirming,
                "POST",
                &format!("/reservations/{id}/confirm"),
                None,
            )
            .await
        });
        let restocking = app.clone();
        requests.spawn(async move {
            send(
                &restocking,
                "POST",
                "/products/apple/restock",
                Some(json!({ "quantity": 1 })),
            )
            .await
        });
    }
    for (status, body) in requests.join_all().await {
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": PAIRS, "available": PAIRS}));
}

// spec/concurrency/concurrent_operations.qnt の二重出荷と同じく、同じ取り置きへの確定を同時に送る。
// 読んでから書くまでに割り込まれると、どちらも取り置き中と見て、両方が在庫を減らす
#[sqlx::test]
async fn concurrent_confirms_of_same_reservation_ship_once(pool: PgPool) {
    warm_up(&pool).await;
    let app = app(pool).await;
    restock(&app, 5).await;
    let id = reserve(&app, 1).await;

    let mut requests = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let app = app.clone();
        requests.spawn(async move {
            send(&app, "POST", &format!("/reservations/{id}/confirm"), None).await
        });
    }
    let statuses: Vec<StatusCode> = requests
        .join_all()
        .await
        .into_iter()
        .map(|(status, _)| status)
        .collect();

    let confirmed = statuses
        .iter()
        .filter(|s| **s == StatusCode::NO_CONTENT)
        .count();
    let conflicts = statuses
        .iter()
        .filter(|s| **s == StatusCode::CONFLICT)
        .count();
    assert_eq!((confirmed, conflicts), (1, 9), "statuses: {statuses:?}");

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 4, "available": 4}));
}

// 同じ取り置きへの確定と取り消しは、どちらか片方だけが成功する。
// 取り消しが在庫の行をロックせずに状態を書くと、確定で減った在庫のまま取り置きが取り消しになり、出荷していない在庫が消える
#[sqlx::test]
async fn concurrent_confirm_and_cancel_of_same_reservation_apply_only_one(pool: PgPool) {
    // 割り込みは読み書きの狭い隙間でしか起きないので、回数を増やして起きやすくする
    const PAIRS: u64 = 20;
    warm_up(&pool).await;
    let app = app(pool).await;
    restock(&app, PAIRS).await;
    for _ in 0..PAIRS {
        reserve(&app, 1).await;
    }

    let mut requests = tokio::task::JoinSet::new();
    for id in 0..PAIRS {
        for action in ["confirm", "cancel"] {
            let app = app.clone();
            requests.spawn(async move {
                let (status, body) =
                    send(&app, "POST", &format!("/reservations/{id}/{action}"), None).await;
                (id, action, status, body)
            });
        }
    }
    let mut confirmed = 0;
    let mut succeeded = std::collections::BTreeMap::new();
    for (id, action, status, body) in requests.join_all().await {
        match status {
            StatusCode::NO_CONTENT => {
                assert_eq!(succeeded.insert(id, action), None, "both applied to {id}");
                if action == "confirm" {
                    confirmed += 1;
                }
            }
            StatusCode::CONFLICT => {}
            _ => panic!("{action} {id}: {status} {body}"),
        }
    }

    for (id, action) in &succeeded {
        let (_, body) = send(&app, "GET", &format!("/reservations/{id}"), None).await;
        let expected = if *action == "confirm" {
            "confirmed"
        } else {
            "cancelled"
        };
        assert_eq!(body["status"], expected, "reservation {id}");
    }
    assert_eq!(succeeded.len() as u64, PAIRS);
    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    let stock = PAIRS - confirmed;
    assert_eq!(body, json!({"stock": stock, "available": stock}));
}

// 商品ごとのロック。ある商品の行がロックされている間も、別の商品への操作は待たずに終わり、同じ商品への操作は待つ
#[sqlx::test]
async fn lock_is_per_product(pool: PgPool) {
    warm_up(&pool).await;
    let app = app(pool.clone()).await;
    restock(&app, 5).await;
    send(
        &app,
        "POST",
        "/products/banana/restock",
        Some(json!({ "quantity": 5 })),
    )
    .await;

    // 実装と同じ強さのロックを取る。FOR UPDATE だと、取り置きの外部キーの確認までそれを待つので、
    // 商品の行をロックしない実装でも同じ商品への操作が待ってしまい、区別できない
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM products WHERE id = 'apple' FOR NO KEY UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let other = tokio::time::timeout(
        Duration::from_secs(5),
        send(
            &app,
            "POST",
            "/reservations",
            Some(json!({ "product": "banana", "quantity": 1 })),
        ),
    )
    .await
    .expect("banana waited for the lock on apple");
    assert_eq!(other.0, StatusCode::CREATED, "{}", other.1);

    let same = tokio::spawn({
        let app = app.clone();
        async move {
            send(
                &app,
                "POST",
                "/reservations",
                Some(json!({ "product": "apple", "quantity": 1 })),
            )
            .await
        }
    });
    // 待っていることは、終わらないことでしか確かめられない。短すぎると、ロックを無視した実装でも終わっていない
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!same.is_finished(), "apple did not wait for the lock");

    holder.rollback().await.unwrap();
    let (status, body) = same.await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

// spec/concurrency/concurrent_operations.qnt の sameIdForOtherProductTest と同じく、別の商品への取り置きを同時に送る。
// 商品ごとのロックだけで、次の ID を読んで +1 する採番を続けると、同じ ID を受け取って主キーの重複で失敗する
#[sqlx::test]
async fn concurrent_reserves_on_different_products_get_distinct_ids(pool: PgPool) {
    // 割り込みは読み書きの狭い隙間でしか起きないので、回数を増やして起きやすくする
    const PER_PRODUCT: u64 = 10;
    warm_up(&pool).await;
    let app = app(pool).await;
    for product in ["apple", "banana"] {
        send(
            &app,
            "POST",
            &format!("/products/{product}/restock"),
            Some(json!({ "quantity": PER_PRODUCT })),
        )
        .await;
    }

    let mut requests = tokio::task::JoinSet::new();
    for _ in 0..PER_PRODUCT {
        for product in ["apple", "banana"] {
            let app = app.clone();
            requests.spawn(async move {
                send(
                    &app,
                    "POST",
                    "/reservations",
                    Some(json!({ "product": product, "quantity": 1 })),
                )
                .await
            });
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    for (status, body) in requests.join_all().await {
        assert_eq!(status, StatusCode::CREATED, "{body}");
        ids.insert(body["id"].as_u64().unwrap());
    }
    assert_eq!(ids.len() as u64, 2 * PER_PRODUCT);
}

// まだ行のない商品には、ロックする行がない。初めての入荷が重なっても、どちらの入荷も失わない
#[sqlx::test]
async fn concurrent_first_restocks_of_new_product_keep_every_update(pool: PgPool) {
    // 割り込みは読み書きの狭い隙間でしか起きないので、回数を増やして起きやすくする
    const PRODUCTS: u64 = 10;
    warm_up(&pool).await;
    let app = app(pool).await;

    let mut requests = tokio::task::JoinSet::new();
    for product in 0..PRODUCTS {
        for _ in 0..2 {
            let app = app.clone();
            requests.spawn(async move {
                send(
                    &app,
                    "POST",
                    &format!("/products/new-{product}/restock"),
                    Some(json!({ "quantity": 1 })),
                )
                .await
            });
        }
    }
    for (status, body) in requests.join_all().await {
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }

    for product in 0..PRODUCTS {
        let (_, body) = send(&app, "GET", &format!("/products/new-{product}"), None).await;
        assert_eq!(body, json!({"stock": 2, "available": 2}), "new-{product}");
    }
}

// 照会は書く処理とロックを取り合わない。書きかけのトランザクションがあっても待たずに、コミット済みの値を返す
#[sqlx::test]
async fn reads_do_not_wait_for_product_lock(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 3).await;
    let id = reserve(&app, 1).await;

    let mut writer = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM products WHERE id = 'apple' FOR NO KEY UPDATE")
        .execute(&mut *writer)
        .await
        .unwrap();
    sqlx::query("UPDATE products SET stock = 100 WHERE id = 'apple'")
        .execute(&mut *writer)
        .await
        .unwrap();

    let (status, body) = tokio::time::timeout(
        Duration::from_secs(5),
        send(&app, "GET", "/products/apple", None),
    )
    .await
    .expect("product read waited for the lock");
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "stock": 3, "available": 2 }));

    let (status, body) = tokio::time::timeout(
        Duration::from_secs(5),
        send(&app, "GET", &format!("/reservations/{id}"), None),
    )
    .await
    .expect("reservation read waited for the lock");
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "reserved");

    writer.rollback().await.unwrap();
}

// 照会は在庫と取り置きを別の文で読む。その間に確定が割り込んでも、両方を同じ時点で読むことを確かめる。
// 取り置きのテーブルを排他ロックして、照会を「在庫を読んだ後、取り置きを読む前」で止め、その間に確定と同じ書き込みをコミットする。
// 文ごとに時点が変わる読み方では、確定前の在庫と確定後の取り置きが混ざり、販売可能数が 1 多く見える
#[sqlx::test]
async fn product_read_sees_stock_and_reservations_at_same_point(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 3).await;
    let id = reserve(&app, 1).await;

    let mut writer = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE reservations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();

    let read = tokio::spawn({
        let app = app.clone();
        async move { send(&app, "GET", "/products/apple", None).await }
    });
    wait_until_blocked_on_lock(&pool, "reservations").await;

    sqlx::query("UPDATE products SET stock = stock - 1 WHERE id = 'apple'")
        .execute(&mut *writer)
        .await
        .unwrap();
    sqlx::query("UPDATE reservations SET status = 'confirmed' WHERE id = $1")
        .bind(id as i64)
        .execute(&mut *writer)
        .await
        .unwrap();
    writer.commit().await.unwrap();

    let (status, body) = read.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "stock": 3, "available": 2 }));
}

// ロックを持ったまま止まった取引があっても、待ち続けない。待ち続けると接続を持ったままになり、
// 接続が尽きると無関係な商品の照会や認証まで止まる。待ちきれなければ、やり直してよいことを 503 で伝える
#[sqlx::test]
async fn waiting_too_long_for_product_lock_is_service_unavailable(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 5).await;

    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM products WHERE id = 'apple' FOR NO KEY UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let response = tokio::time::timeout(
        Duration::from_secs(10),
        send(
            &app,
            "POST",
            "/reservations",
            Some(json!({ "product": "apple", "quantity": 1 })),
        ),
    )
    .await;
    holder.rollback().await.unwrap();

    let (status, body) = response.expect("the request kept waiting for the lock");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "Busy", "{body}");
}
