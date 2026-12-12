use std::time::Duration;

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use stock_reservation_api::domain::inventory::MAX_STOCK;
use stock_reservation_api::http::MAX_BATCH_ITEMS;

use client::{ALICE, BOB, PRODUCT, app, reserve, reserve_as, restock, send, send_as, warm_up};

mod client;

#[sqlx::test]
async fn restock_increases_stock_and_available(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": 0, "available": 0}));

    let quantity = 5;
    let (status, _) = send(
        &app,
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": quantity })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": quantity, "available": quantity}));
}

#[sqlx::test]
async fn reserve_returns_id_and_decreases_available(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;

    let reserved = 2;
    let (status, body) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": reserved })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body, json!({"id": 0}));

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": stock, "available": stock - reserved}));
}

#[sqlx::test]
async fn get_reservation_returns_quantity_and_status(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 2).await;

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": 2, "status": "reserved"})
    );
}

#[sqlx::test]
async fn confirm_reduces_stock(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;
    let reserved = 2;
    reserve(&app, reserved).await;

    let (status, _) = send(&app, "POST", "/reservations/0/confirm", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"stock": stock - reserved, "available": stock - reserved})
    );

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": reserved, "status": "confirmed"})
    );
}

#[sqlx::test]
async fn cancel_restores_available(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;
    let reserved = 2;
    reserve(&app, reserved).await;

    let (status, _) = send(&app, "POST", "/reservations/0/cancel", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": stock, "available": stock}));

    let (status, body) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": reserved, "status": "cancelled"})
    );
}

#[sqlx::test]
async fn reserve_over_available_is_conflict(pool: PgPool) {
    let app = app(pool).await;
    let stock = 5;
    restock(&app, stock).await;
    let (_, before) = send(&app, "GET", "/products/apple", None).await;

    let (status, _) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": stock + 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, after) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(after, before);
}

// 取り置きが 1 件もないと available == stock なので、在庫数と比べる誤りを区別できない。
// 先に取り置いてから、在庫数以内だが販売可能数を超える数量を試す
#[sqlx::test]
async fn reserve_over_available_with_reservations_is_conflict(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 3).await;

    let (status, _) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 5, "available": 2}));
}

#[sqlx::test]
async fn confirmed_reservation_cannot_change(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 2).await;
    send(&app, "POST", "/reservations/0/confirm", None).await;
    let (_, inventory_before) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_before) = send(&app, "GET", "/reservations/0", None).await;

    for action in ["confirm", "cancel"] {
        let uri = format!("/reservations/0/{action}");
        let (status, _) = send(&app, "POST", &uri, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}");
    }

    let (_, inventory_after) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_after) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(inventory_after, inventory_before);
    assert_eq!(reservation_after, reservation_before);
}

#[sqlx::test]
async fn cancelled_reservation_cannot_change(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    reserve(&app, 2).await;
    send(&app, "POST", "/reservations/0/cancel", None).await;
    let (_, inventory_before) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_before) = send(&app, "GET", "/reservations/0", None).await;

    for action in ["confirm", "cancel"] {
        let uri = format!("/reservations/0/{action}");
        let (status, _) = send(&app, "POST", &uri, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}");
    }

    let (_, inventory_after) = send(&app, "GET", "/products/apple", None).await;
    let (_, reservation_after) = send(&app, "GET", "/reservations/0", None).await;
    assert_eq!(inventory_after, inventory_before);
    assert_eq!(reservation_after, reservation_before);
}

#[sqlx::test]
async fn zero_quantity_is_bad_request(pool: PgPool) {
    let app = app(pool).await;

    for uri in ["/products/apple/restock", "/reservations"] {
        let (status, _) = send(
            &app,
            "POST",
            uri,
            Some(json!({ "product": PRODUCT, "quantity": 0 })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }

    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 0, "available": 0}));
}

#[sqlx::test]
async fn unknown_reservation_is_not_found(pool: PgPool) {
    let app = app(pool).await;

    for (method, uri) in [
        ("GET", "/reservations/0"),
        ("POST", "/reservations/0/confirm"),
        ("POST", "/reservations/0/cancel"),
    ] {
        let (status, _) = send(&app, method, uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
}

#[sqlx::test]
async fn rejected_body_returns_json_error(pool: PgPool) {
    let app = app(pool).await;

    // `send` は妥当な JSON しか送れないため、空 body を壊れた JSON の代わりにする
    for (body, expected) in [
        (Some(json!({})), StatusCode::UNPROCESSABLE_ENTITY),
        (
            Some(json!({ "product": PRODUCT, "quantity": -1 })),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (None, StatusCode::BAD_REQUEST),
    ] {
        for uri in ["/products/apple/restock", "/reservations"] {
            let (status, response) = send(&app, "POST", uri, body.clone()).await;
            assert_eq!(status, expected, "{uri} {body:?}");
            assert!(response["error"].is_string(), "{uri} {body:?}: {response}");
        }
    }
}

#[sqlx::test]
async fn restock_over_stock_limit_is_conflict(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, MAX_STOCK).await;
    let (_, before) = send(&app, "GET", "/products/apple", None).await;

    let (status, _) = send(
        &app,
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, after) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after, before);
}

#[sqlx::test]
async fn rejected_path_returns_json_error(pool: PgPool) {
    let app = app(pool).await;

    for (method, uri) in [
        ("GET", "/reservations/abc"),
        ("POST", "/reservations/abc/confirm"),
        ("POST", "/reservations/abc/cancel"),
    ] {
        let (status, response) = send(&app, method, uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {uri}");
        assert!(response["error"].is_string(), "{method} {uri}: {response}");
    }
}

#[sqlx::test]
async fn database_failure_returns_json_error(pool: PgPool) {
    let app = app(pool.clone()).await;
    pool.close().await;

    for (method, uri, body) in [
        ("GET", "/products/apple", None),
        (
            "POST",
            "/products/apple/restock",
            Some(json!({ "quantity": 1 })),
        ),
        (
            "POST",
            "/reservations",
            Some(json!({ "product": PRODUCT, "quantity": 1 })),
        ),
        ("GET", "/reservations/0", None),
        ("POST", "/reservations/0/confirm", None),
        ("POST", "/reservations/0/cancel", None),
    ] {
        let (status, response) = send(&app, method, uri, body).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{method} {uri}");
        assert!(response["error"].is_string(), "{method} {uri}: {response}");
    }
}

// spec/concurrent_operations.qnt の lastItemOversoldTest で示した「最後の 1 個の争奪」を、実装に同時リクエストで確かめる。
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

#[sqlx::test]
async fn request_without_valid_token_is_unauthorized(pool: PgPool) {
    let app = app(pool).await;

    for token in [None, Some("unknown-token")] {
        for (method, uri, body) in [
            ("GET", "/products/apple", None),
            (
                "POST",
                "/products/apple/restock",
                Some(json!({ "quantity": 1 })),
            ),
            (
                "POST",
                "/reservations",
                Some(json!({ "product": PRODUCT, "quantity": 1 })),
            ),
            ("GET", "/reservations/0", None),
            ("POST", "/reservations/0/confirm", None),
            ("POST", "/reservations/0/cancel", None),
        ] {
            let (status, response) = send_as(&app, token, method, uri, body).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{token:?} {method} {uri}");
            assert!(response["error"].is_string(), "{method} {uri}: {response}");
        }
    }

    let (status, _) = send_as(&app, None, "GET", "/health", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn only_admin_can_restock(pool: PgPool) {
    let app = app(pool).await;

    let (status, response) = send_as(
        &app,
        Some(ALICE),
        "POST",
        "/products/apple/restock",
        Some(json!({ "quantity": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(response["error"].is_string(), "{response}");

    let (_, body) = send_as(&app, Some(ALICE), "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 0, "available": 0}));
}

// 他人の取り置きは、存在しない ID と同じく 404 にする。403 にすると ID の存在が分かってしまう
#[sqlx::test]
async fn others_reservation_is_not_found(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;
    let id = reserve_as(&app, ALICE, 2).await;

    for (method, uri) in [
        ("GET", format!("/reservations/{id}")),
        ("POST", format!("/reservations/{id}/confirm")),
        ("POST", format!("/reservations/{id}/cancel")),
    ] {
        let (status, _) = send_as(&app, Some(BOB), method, &uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }

    let (status, body) = send_as(
        &app,
        Some(ALICE),
        "GET",
        &format!("/reservations/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "reserved");

    let (status, _) = send_as(
        &app,
        Some(ALICE),
        "POST",
        &format!("/reservations/{id}/confirm"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

// spec/concurrent_operations.qnt の反例と同じく、確定と入荷を同時に走らせる。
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

// 確定済み・取り消し済みでも、持ち主以外には 404 にする。409 を返すと状態を教えてしまう
#[sqlx::test]
async fn others_finished_reservation_is_not_found(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;

    for action in ["confirm", "cancel"] {
        let id = reserve_as(&app, ALICE, 1).await;
        let (status, _) = send_as(
            &app,
            Some(ALICE),
            "POST",
            &format!("/reservations/{id}/{action}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        for (method, uri) in [
            ("GET", format!("/reservations/{id}")),
            ("POST", format!("/reservations/{id}/confirm")),
            ("POST", format!("/reservations/{id}/cancel")),
        ] {
            let (status, _) = send_as(&app, Some(BOB), method, &uri, None).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "after {action}: {method} {uri}"
            );
        }
    }
}

// spec/concurrent_operations.qnt の二重出荷と同じく、同じ取り置きへの確定を同時に送る。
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

// next_id が既存の ID より小さく戻っていると、新しい取り置きが既存の ID を受け取る。
// そのとき既存の取り置きを黙って上書きせず、失敗させる。DB を手で直した後やバックアップの復元で起こりうる
#[sqlx::test]
async fn reserve_with_used_id_fails_without_overwriting(pool: PgPool) {
    let app = app(pool.clone()).await;
    restock(&app, 5).await;
    reserve_as(&app, ALICE, 1).await;
    sqlx::query("SELECT setval('reservation_ids', 0, false)")
        .execute(&pool)
        .await
        .unwrap();

    let (status, _) = send_as(
        &app,
        Some(BOB),
        "POST",
        "/reservations",
        Some(json!({ "product": PRODUCT, "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

    let (status, body) = send_as(&app, Some(ALICE), "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": 0, "product": PRODUCT, "quantity": 1, "status": "reserved"})
    );
    let (status, _) = send_as(&app, Some(BOB), "GET", "/reservations/0", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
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

// 拒否の理由は spec の outcome と同じ名前の code で返す。409 は理由が 3 つあり、状態コードだけでは区別できない
#[sqlx::test]
async fn rejection_carries_spec_outcome_as_code(pool: PgPool) {
    let app = app(pool).await;
    // 確定で在庫が 1 減るので、上限まで入荷しておくと、残りの余裕は 1 になる
    restock(&app, MAX_STOCK).await;
    let confirmed = reserve(&app, 1).await;
    send(
        &app,
        "POST",
        &format!("/reservations/{confirmed}/confirm"),
        None,
    )
    .await;

    for (method, uri, body, status, code) in [
        (
            "POST",
            "/reservations".to_string(),
            Some(json!({ "product": PRODUCT, "quantity": 0 })),
            StatusCode::BAD_REQUEST,
            "InvalidQuantity",
        ),
        (
            "POST",
            "/reservations/99/confirm".to_string(),
            None,
            StatusCode::NOT_FOUND,
            "NotFound",
        ),
        (
            "POST",
            format!("/reservations/{confirmed}/cancel"),
            None,
            StatusCode::CONFLICT,
            "NotReserved",
        ),
        (
            "POST",
            "/reservations".to_string(),
            Some(json!({ "product": PRODUCT, "quantity": MAX_STOCK })),
            StatusCode::CONFLICT,
            "AvailableShortage",
        ),
        (
            "POST",
            "/products/apple/restock".to_string(),
            Some(json!({ "quantity": 2 })),
            StatusCode::CONFLICT,
            "StockLimitExceeded",
        ),
    ] {
        let (actual, response) = send(&app, method, &uri, body).await;
        assert_eq!(actual, status, "{method} {uri}: {response}");
        assert_eq!(response["code"], code, "{method} {uri}: {response}");
        assert!(response["error"].is_string(), "{method} {uri}: {response}");
    }
}

// 商品ごとの在庫は互いに独立している。ある商品の在庫で、別の商品の取り置きは受けない
#[sqlx::test]
async fn products_are_independent(pool: PgPool) {
    let app = app(pool).await;
    restock(&app, 5).await;

    let (status, response) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": "banana", "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(response["code"], "AvailableShortage");

    send(
        &app,
        "POST",
        "/products/banana/restock",
        Some(json!({ "quantity": 3 })),
    )
    .await;
    let (status, body) = send(
        &app,
        "POST",
        "/reservations",
        Some(json!({ "product": "banana", "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = body["id"].as_u64().unwrap();
    send(&app, "POST", &format!("/reservations/{id}/confirm"), None).await;

    let (_, body) = send(&app, "GET", &format!("/reservations/{id}"), None).await;
    assert_eq!(
        body,
        json!({"id": id, "product": "banana", "quantity": 2, "status": "confirmed"})
    );
    let (_, body) = send(&app, "GET", "/products/banana", None).await;
    assert_eq!(body, json!({"stock": 1, "available": 1}));
    let (_, body) = send(&app, "GET", "/products/apple", None).await;
    assert_eq!(body, json!({"stock": 5, "available": 5}));
}

// 入荷したことのない商品は、在庫 0 として見える。存在を区別する 404 は返さない
#[sqlx::test]
async fn unknown_product_has_no_stock(pool: PgPool) {
    let app = app(pool).await;

    let (status, body) = send(&app, "GET", "/products/unknown", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"stock": 0, "available": 0}));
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

// spec/concurrent_operations.qnt の sameIdForOtherProductTest と同じく、別の商品への取り置きを同時に送る。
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

// spec/lock_order.qnt と同じく、逆の順番で商品を書いたまとめての取り置きを同時に送る。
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
