use std::time::Duration;

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::services::inventory::MAX_BATCH_ITEMS;

use crate::client::{ALICE, app, restock, send, send_as, warm_up};

// まとめて取り置くと、全部成功するか、全部取り消すかのどちらか。ID はリクエストに書いた順に返す
#[sqlx::test]
async fn batch_reservation_is_all_or_nothing(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    send(
        &app,
        "POST",
        "/products/banana/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;

    for items in [
        json!([{ "product": "apple", "quantity": 2 }, { "product": "banana", "quantity": 2 }]),
        // 同じ商品を 2 回書くと、2 つ目は 1 つ目を取り置いた後の販売可能数と比べる
        json!([{ "product": "apple", "quantity": 3 }, { "product": "apple", "quantity": 3 }]),
    ] {
        let (status, response) = send(
            &app,
            "POST",
            "/reservations/batch",
            Some(json!({ "items": items })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{items}: {response}");
        assert_eq!(response["code"], "AvailableShortage", "{items}: {response}");
    }
    for (product, available) in [("apple", 5), ("banana", 1)] {
        let (_, body) = send(&app, "GET", &format!("/products/{product}"), None).await;
        assert_eq!(body["available"], available, "{product}");
    }

    let (status, body) = send_as(
        &app,
        Some(ALICE),
        "POST",
        "/reservations/batch",
        Some(json!({ "items": [
            { "product": "banana", "quantity": 1 },
            { "product": "apple", "quantity": 2 },
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let ids: Vec<u64> = serde_json::from_value(body["ids"].clone()).unwrap();
    assert_eq!(ids.len(), 2);
    for (id, product, quantity) in [(ids[0], "banana", 1), (ids[1], "apple", 2)] {
        let (_, body) = send_as(
            &app,
            Some(ALICE),
            "GET",
            &format!("/reservations/{id}"),
            None,
        )
        .await;
        assert_eq!(
            body,
            json!({"id": id, "product": product, "quantity": quantity, "status": "reserved"})
        );
    }
}

#[sqlx::test]
async fn empty_batch_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    let (status, response) = send(
        &app,
        "POST",
        "/reservations/batch",
        Some(json!({ "items": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(response["code"], "InvalidQuantity");
}

// 1 件ずつの取り置きと spec の reserve は、数量 0 を在庫不足より先に拒む。
// まとめての取り置きも、ほかの品目の在庫によらず同じ理由で拒む
#[sqlx::test]
async fn zero_quantity_in_batch_is_bad_request_before_stock_checks(pool: PgPool) {
    let app = app(pool).await;
    send(
        &app,
        "POST",
        "/products/banana/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;

    // apple は入荷したことがなく、名前の順で banana より先にロックする
    let (status, response) = send(
        &app,
        "POST",
        "/reservations/batch",
        Some(json!({ "items": [
            { "product": "banana", "quantity": 0 },
            { "product": "apple", "quantity": 1 },
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    assert_eq!(response["code"], "InvalidQuantity");
}

// spec/concurrency/lock_order.qnt と同じく、逆の順番で商品を書いたまとめての取り置きを同時に送る。
// 書かれた順にロックを取ると互いを待って止まり、PostgreSQL がデッドロックとして片方を失敗させる
#[sqlx::test]
async fn opposite_order_batches_do_not_deadlock(pool: PgPool) {
    // 割り込みは読み書きの狭い隙間でしか起きないので、回数を増やして起きやすくする
    const PAIRS: u64 = 10;
    warm_up(&pool).await;
    let app = app(pool).await;
    for product in ["apple", "banana"] {
        send(
            &app,
            "POST",
            &format!("/products/{product}/restock"),
            Some(json!({ "quantity": 2 * PAIRS })),
        )
        .await;
    }

    let mut requests = tokio::task::JoinSet::new();
    for _ in 0..PAIRS {
        for order in [["apple", "banana"], ["banana", "apple"]] {
            let app = app.clone();
            requests.spawn(async move {
                let items: Vec<_> = order
                    .iter()
                    .map(|product| json!({ "product": product, "quantity": 1 }))
                    .collect();
                send(
                    &app,
                    "POST",
                    "/reservations/batch",
                    Some(json!({ "items": items })),
                )
                .await
            });
        }
    }
    for (status, body) in requests.join_all().await {
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
}

// 1 回で取り置ける商品の数には上限がある。上限がないと、1 つのリクエストが多数の行のロックを長く持ち続けられる
#[sqlx::test]
async fn too_large_batch_is_bad_request(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, MAX_BATCH_ITEMS as u64 + 1).await;

    let items =
        |n: usize| json!({ "items": vec![json!({ "product": "apple", "quantity": 1 }); n] });
    let (status, response) = send(
        &app,
        "POST",
        "/reservations/batch",
        Some(items(MAX_BATCH_ITEMS + 1)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    assert_eq!(response["code"], "TooManyItems");

    let (status, body) = send(
        &app,
        "POST",
        "/reservations/batch",
        Some(items(MAX_BATCH_ITEMS)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

// spec/concurrency/lock_order.qnt の lockOrderSkipMissing のとおり、先のロックで行のない商品を素通りすると、
// 取り置くときに取り直すロックで名前の順が崩れ、初めての入荷と重なるとデッドロックする。
// 行のない商品は販売可能数 0 なので、先のロックの時点で拒否し、ほかの商品のロックを待たない
#[sqlx::test]
async fn batch_with_unstocked_product_is_rejected_before_waiting(pool: PgPool) {
    let app = app(pool.clone()).await;
    send(
        &app,
        "POST",
        "/products/banana/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;

    // banana の行ロックを持ち続ける。apple は入荷したことがなく行がない
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT stock FROM products WHERE id = 'banana' FOR NO KEY UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let response = tokio::time::timeout(
        Duration::from_secs(3),
        send(
            &app,
            "POST",
            "/reservations/batch",
            Some(json!({ "items": [
                { "product": "banana", "quantity": 1 },
                { "product": "apple", "quantity": 1 },
            ] })),
        ),
    )
    .await;
    holder.rollback().await.unwrap();

    let (status, body) = response.expect("the batch waited for the lock on banana");
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AvailableShortage", "{body}");
}
