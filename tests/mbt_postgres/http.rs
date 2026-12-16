//! 在庫と利用者の操作を HTTP 越しに spec と照合する。サービスを直接呼ぶ照合が見ない、
//! 状態コードと `code` の対応、Bearer の読み取り、本文と応答の形を見る
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use quint_connect::quint_run;
use serde_json::{Value, json};
use stock_reservation_api::services::inventory::ReservationState;
use tower::ServiceExt;

use crate::Postgres;
use crate::driver::{Answer, Api, Listed, ServiceDriver};
use crate::spec::Outcome;
use crate::users::{self, ServiceUsers, SpecRole, UsersApi, UsersDriver};

/// Backend::reset が入れる管理者。利用者のトークンは ID と同じ文字列にしてある
const ADMIN: &str = "admin";

struct HttpApi(Router);

impl HttpApi {
    async fn send(
        &self,
        token: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> anyhow::Result<(StatusCode, Value)> {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))?;
        let response = self.0.clone().oneshot(request).await?;
        let status = response.status();
        let bytes = response.into_body().collect().await?.to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        Ok((status, body))
    }

    /// 成功なら本文を、spec の拒否なら Outcome を返す。それ以外の応答は照合を止める
    async fn command(
        &self,
        token: &str,
        uri: &str,
        body: Value,
        success: StatusCode,
    ) -> Answer<Value> {
        let (status, body) = self.send(token, "POST", uri, Some(body)).await?;
        if status == success {
            return Ok(Ok(body));
        }
        let code = body["code"].as_str().unwrap_or_default();
        // 状態コードと code の組は docs/api.md の拒否の一覧どおりに書く。
        // error.rs から作ると、対応の誤りがこの照合でも同じ誤りになって見つからない
        let outcome = match (status, code) {
            (StatusCode::BAD_REQUEST, "InvalidQuantity") => Outcome::InvalidQuantity,
            (StatusCode::NOT_FOUND, "NotFound") => Outcome::NotFound,
            (StatusCode::CONFLICT, "NotReserved") => Outcome::NotReserved,
            (StatusCode::CONFLICT, "AvailableShortage") => Outcome::AvailableShortage,
            (StatusCode::CONFLICT, "StockLimitExceeded") => Outcome::StockLimitExceeded,
            (StatusCode::CONFLICT, "Expired") => Outcome::Expired,
            _ => anyhow::bail!("POST {uri}: not an outcome of the spec: {status} {body}"),
        };
        Ok(Err(outcome))
    }

    async fn query(&self, token: &str, uri: &str) -> anyhow::Result<Value> {
        let (status, body) = self.send(token, "GET", uri, None).await?;
        anyhow::ensure!(status == StatusCode::OK, "GET {uri}: {status} {body}");
        Ok(body)
    }
}

fn number(value: &Value) -> anyhow::Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("not a number: {value}"))
}

fn state(value: &Value) -> anyhow::Result<ReservationState> {
    Ok(match value.as_str() {
        Some("reserved") => ReservationState::Reserved,
        Some("confirmed") => ReservationState::Confirmed,
        Some("cancelled") => ReservationState::Cancelled,
        Some("expired") => ReservationState::Expired,
        _ => anyhow::bail!("unknown reservation status: {value}"),
    })
}

impl Api for HttpApi {
    async fn restock(&self, product: &str, quantity: u64) -> Answer<()> {
        let uri = format!("/products/{product}/restock");
        let answer = self
            .command(
                ADMIN,
                &uri,
                json!({ "quantity": quantity }),
                StatusCode::NO_CONTENT,
            )
            .await?;
        Ok(answer.map(drop))
    }

    async fn reserve(&self, user: &str, product: &str, quantity: u64) -> Answer<u64> {
        let body = json!({ "product": product, "quantity": quantity });
        match self
            .command(user, "/reservations", body, StatusCode::CREATED)
            .await?
        {
            Ok(body) => Ok(Ok(number(&body["id"])?)),
            Err(outcome) => Ok(Err(outcome)),
        }
    }

    async fn reserve_batch(&self, user: &str, items: &[(String, u64)]) -> Answer<Vec<u64>> {
        let items: Vec<Value> = items
            .iter()
            .map(|(product, quantity)| json!({ "product": product, "quantity": quantity }))
            .collect();
        let body = json!({ "items": items });
        match self
            .command(user, "/reservations/batch", body, StatusCode::CREATED)
            .await?
        {
            Ok(body) => {
                let ids = body["ids"]
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("no ids: {body}"))?;
                Ok(Ok(ids.iter().map(number).collect::<anyhow::Result<_>>()?))
            }
            Err(outcome) => Ok(Err(outcome)),
        }
    }

    async fn confirm(&self, user: &str, id: u64) -> Answer<()> {
        let uri = format!("/reservations/{id}/confirm");
        let answer = self
            .command(user, &uri, Value::Null, StatusCode::NO_CONTENT)
            .await?;
        Ok(answer.map(drop))
    }

    async fn cancel(&self, user: &str, id: u64) -> Answer<()> {
        let uri = format!("/reservations/{id}/cancel");
        let answer = self
            .command(user, &uri, Value::Null, StatusCode::NO_CONTENT)
            .await?;
        Ok(answer.map(drop))
    }

    async fn product(&self, product: &str) -> anyhow::Result<(u64, u64)> {
        let body = self.query(ADMIN, &format!("/products/{product}")).await?;
        Ok((number(&body["stock"])?, number(&body["available"])?))
    }

    async fn reservations(
        &self,
        user: &str,
        after: Option<u64>,
        limit: usize,
    ) -> anyhow::Result<(Vec<Listed>, Option<u64>)> {
        let mut uri = format!("/reservations?limit={limit}");
        if let Some(after) = after {
            uri.push_str(&format!("&after={after}"));
        }
        let body = self.query(user, &uri).await?;
        let items = body["items"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("no items: {body}"))?
            .iter()
            .map(|item| {
                let product = item["product"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("no product: {item}"))?;
                Ok((
                    number(&item["id"])?,
                    product.to_owned(),
                    number(&item["quantity"])?,
                    state(&item["status"])?,
                ))
            })
            .collect::<anyhow::Result<_>>()?;
        let next = match &body["next"] {
            Value::Null => None,
            next => Some(number(next)?),
        };
        Ok((items, next))
    }
}

#[quint_run(
    spec = "spec/inventory/batch_reservation_test.qnt",
    main = "batchReservationTest",
    step = "batchStep",
    max_samples = 100
)]
fn http_simulation() -> impl Driver {
    ServiceDriver::new(Postgres::connect(), |db| {
        HttpApi(stock_reservation_api::app(db.pool.clone()))
    })
}

/// 利用者の操作を HTTP 越しに呼ぶ。最初の管理者は API ではなく CLI で作るので、サービスを直接呼ぶ
struct HttpUsers {
    http: HttpApi,
    service: ServiceUsers,
}

impl HttpUsers {
    async fn call(
        &self,
        token: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
        success: StatusCode,
    ) -> users::Answer<Value> {
        let (status, body) = self.http.send(token, method, uri, body).await?;
        if status == success {
            return Ok(Ok(body));
        }
        let code = body["code"].as_str().unwrap_or_default();
        // docs/api.md の拒否の一覧どおりに書く。401 と 403 は code を持たない
        let outcome = match (status, code) {
            (StatusCode::UNAUTHORIZED, "") => users::Outcome::Unauthorized,
            (StatusCode::FORBIDDEN, "") => users::Outcome::Forbidden,
            (StatusCode::CONFLICT, "UserExists") => users::Outcome::AlreadyExists,
            (StatusCode::NOT_FOUND, "UserNotFound") => users::Outcome::NotFound,
            (StatusCode::BAD_REQUEST, "CannotDeleteSelf") => users::Outcome::CannotDeleteSelf,
            (StatusCode::CONFLICT, "LastAdmin") => users::Outcome::LastAdmin,
            _ => anyhow::bail!("{method} {uri}: not an outcome of the spec: {status} {body}"),
        };
        Ok(Err(outcome))
    }

    fn issued(answer: users::Answer<Value>) -> users::Answer<String> {
        Ok(match answer? {
            Ok(body) => Ok(body["token"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("no token: {body}"))?
                .to_owned()),
            Err(outcome) => Err(outcome),
        })
    }
}

impl UsersApi for HttpUsers {
    async fn create_admin(&self, id: &str) -> users::Answer<String> {
        self.service.create_admin(id).await
    }

    async fn register(&self, token: &str, id: &str, role: SpecRole) -> users::Answer<String> {
        let body = json!({ "id": id, "admin": role == SpecRole::Admin });
        Self::issued(
            self.call(token, "POST", "/users", Some(body), StatusCode::CREATED)
                .await,
        )
    }

    async fn reissue(&self, token: &str, id: &str) -> users::Answer<String> {
        let uri = format!("/users/{id}/token");
        Self::issued(self.call(token, "POST", &uri, None, StatusCode::OK).await)
    }

    async fn delete(&self, token: &str, id: &str) -> users::Answer<()> {
        let uri = format!("/users/{id}");
        let answer = self
            .call(token, "DELETE", &uri, None, StatusCode::NO_CONTENT)
            .await?;
        Ok(answer.map(drop))
    }

    /// API には自分が誰かを返す口がないので、認証を通るかは HTTP で、誰として通るかはサービスで見る。
    /// 一覧は認証された誰でも呼べ、状態を変えない
    async fn authenticate(&self, token: &str) -> users::Answer<String> {
        let accepted = self
            .call(token, "GET", "/reservations", None, StatusCode::OK)
            .await?;
        let id = self.service.authenticate(token).await?;
        anyhow::ensure!(
            accepted.is_ok() == id.is_ok(),
            "HTTP answered {accepted:?} but the service authenticates as {id:?}"
        );
        Ok(id)
    }
}

#[quint_run(
    spec = "spec/users/users_test.qnt",
    main = "usersTest",
    max_samples = 100
)]
fn http_users_simulation() -> impl Driver {
    UsersDriver::new(|db| HttpUsers {
        http: HttpApi(stock_reservation_api::app(db.pool.clone())),
        service: ServiceUsers::new(db),
    })
}
