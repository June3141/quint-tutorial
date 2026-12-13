//! サーバーのバイナリを実際に起動し、SIGTERM で処理中のリクエストを終えてから止まることを確かめる。
//! シグナルの受け取りから止まり方までを通して見るため、アプリを組み立てる関数ではなくバイナリを使う
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

use axum::http::StatusCode;
use sqlx::PgPool;

use crate::client::{ADMIN, app, restock, wait_until_blocked_on_lock};

/// テストが失敗しても、起動したサーバーを残さない
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn start(pool: &PgPool, addr: SocketAddr) -> Self {
        let child = Command::new(env!("CARGO_BIN_EXE_stock-reservation-api"))
            .env("DATABASE_URL", database_url(pool))
            .env("BIND_ADDR", addr.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self(child)
    }

    fn terminate(&self) {
        let status = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
    }

    async fn exit_status(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return Some(status);
            }
            if tokio::time::Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// #[sqlx::test] が作ったテスト用の DB を指す接続先。サーバーにも同じ DB を使わせる
fn database_url(pool: &PgPool) -> String {
    let base = std::env::var("DATABASE_URL").unwrap();
    let (server, _) = base.rsplit_once('/').unwrap();
    let database = pool.connect_options().get_database().unwrap().to_owned();
    format!("{server}/{database}")
}

fn free_addr() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

/// 状態コードだけを返す。サーバーの外から HTTP で送るので、アプリを直接呼ぶ send は使えない
async fn request(
    addr: SocketAddr,
    method: &'static str,
    path: &'static str,
    body: &'static str,
) -> std::io::Result<u16> {
    tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\
             Authorization: Bearer {ADMIN}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        let code = response
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or(0);
        Ok(code)
    })
    .await
    .unwrap()
}

async fn wait_until_ready(addr: SocketAddr) {
    for _ in 0..250 {
        if matches!(request(addr, "GET", "/health", "").await, Ok(200)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("server did not start on {addr}");
}

#[sqlx::test]
async fn sigterm_waits_for_in_flight_request(pool: PgPool) {
    restock(&app(pool.clone()).await, 1).await;
    let addr = free_addr();
    let mut server = Server::start(&pool, addr);
    wait_until_ready(addr).await;

    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM products WHERE id = 'apple' FOR NO KEY UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();
    let reserve = tokio::spawn(request(
        addr,
        "POST",
        "/reservations",
        r#"{"product": "apple", "quantity": 1}"#,
    ));
    wait_until_blocked_on_lock(&pool, "products").await;

    server.terminate();
    assert_eq!(
        server.exit_status(Duration::from_millis(500)).await,
        None,
        "server stopped without waiting for the in-flight request"
    );

    holder.rollback().await.unwrap();
    assert_eq!(
        reserve.await.unwrap().unwrap(),
        StatusCode::CREATED.as_u16()
    );
    let status = server
        .exit_status(Duration::from_secs(10))
        .await
        .expect("server did not stop after the request finished");
    assert!(status.success(), "{status}");
}
