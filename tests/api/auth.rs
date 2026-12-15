use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

use crate::client::{ALICE, BOB, PRODUCT, app, reserve_as, restock, send_as};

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

// 認証方式の名前 Bearer は、HTTP の決まり (RFC 7235) で大文字と小文字を区別しない。
// 区別すると、小文字で送るクライアントのリクエストが 401 になる
#[sqlx::test]
async fn bearer_scheme_is_case_insensitive(pool: PgPool) {
    let app = app(pool).await;

    for (authorization, expected) in [
        (format!("bearer {ALICE}"), StatusCode::OK),
        (format!("BEARER {ALICE}"), StatusCode::OK),
        (format!("Basic {ALICE}"), StatusCode::UNAUTHORIZED),
        (format!("Bearer{ALICE}"), StatusCode::UNAUTHORIZED),
    ] {
        let request = Request::builder()
            .uri("/products/apple")
            .header("authorization", &authorization)
            .body(Body::empty())
            .unwrap();
        let status = app.clone().oneshot(request).await.unwrap().status();
        assert_eq!(status, expected, "{authorization}");
    }
}
