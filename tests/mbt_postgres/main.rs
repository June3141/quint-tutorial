//! サービスを PostgreSQL の保存先で spec と照合する。在庫は spec/batch_reservation_test.qnt、利用者は users.rs が見る。
//! メモリ上の保存先の MBT が見ない、SQL の条件、型の変換、トランザクションの取り消しを照合する。
//! 同時に走る操作は照合しない (spec の操作は 1 つずつ進む)。並行性は spec の並行性のモデルと API テストが見る
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use quint_connect::quint_run;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool};
use stock_reservation_api::domain::inventory::{Reservation, Status};
use stock_reservation_api::domain::user::UserId;
use stock_reservation_api::infrastructure::postgres::{PgInventoryReader, PgInventoryUnitOfWork};

use driver::{Backend, ServiceDriver};

#[path = "../../crates/services/tests/services/mbt_driver.rs"]
mod driver;
#[path = "../../crates/domain/tests/mbt/spec.rs"]
mod spec;
mod users;

/// MBT のためだけに作る DB。DATABASE_URL の DB は使わず、終わったら消す
struct Postgres {
    pool: PgPool,
    server: PgConnectOptions,
    name: String,
    // spec の時刻。接続を貸し出すたびに stock_reservation.now に設定し、DB の時刻を spec にそろえる
    now: Arc<AtomicU64>,
}

async fn set_now(conn: &mut PgConnection, now: u64) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('stock_reservation.now', $1, false)")
        .bind(now.to_string())
        .execute(conn)
        .await?;
    Ok(())
}

impl Postgres {
    async fn connect() -> Self {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is set (see .env.sample)");
        let server: PgConnectOptions = url.parse().expect("DATABASE_URL is a PostgreSQL URL");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("mbt_{}_{nanos}", std::process::id());
        let mut admin = PgConnection::connect_with(&server).await.expect("connect");
        // 名前は上で数字だけから作るので、組み立てた SQL に外からの値は入らない
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await
            .expect("create database");

        let now = Arc::new(AtomicU64::new(0));
        let (on_connect, on_acquire) = (now.clone(), now.clone());
        let pool = PgPoolOptions::new()
            .after_connect(move |conn, _| {
                let now = on_connect.load(Ordering::SeqCst);
                Box::pin(set_now(conn, now))
            })
            .before_acquire(move |conn, _| {
                let now = on_acquire.load(Ordering::SeqCst);
                Box::pin(async move { set_now(conn, now).await.map(|()| true) })
            })
            .connect_with(server.clone().database(&name))
            .await
            .expect("connect to the MBT database");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrate");

        Self {
            pool,
            server,
            name,
            now,
        }
    }
}

impl Drop for Postgres {
    fn drop(&mut self) {
        let (server, name) = (self.server.clone(), self.name.clone());
        // Drop は async にできないので、別のスレッドの実行環境で消す
        let dropped = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(async {
                    let mut admin = PgConnection::connect_with(&server).await?;
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&mut admin)
                    .await?;
                    Ok::<_, anyhow::Error>(())
                })
        })
        .join();
        if !matches!(dropped, Ok(Ok(()))) {
            eprintln!("failed to drop the MBT database {}", self.name);
        }
    }
}

impl Backend for Postgres {
    type UnitOfWork = PgInventoryUnitOfWork;

    type Reader = PgInventoryReader;

    fn unit_of_work(&self) -> PgInventoryUnitOfWork {
        PgInventoryUnitOfWork::new(self.pool.clone())
    }

    fn reader(&self) -> PgInventoryReader {
        PgInventoryReader::new(self.pool.clone())
    }

    // 取り置きの持ち主は利用者の行を参照するので、spec の USERS を入れておく
    async fn reset(&mut self) -> anyhow::Result<()> {
        self.now.store(0, Ordering::SeqCst);
        sqlx::raw_sql(
            "TRUNCATE reservations, products, users;
             ALTER SEQUENCE reservation_ids RESTART;
             INSERT INTO users (id, token_hash, admin, token_expires_at)
             SELECT id, sha256(convert_to(id, 'UTF8')), false, 0
             FROM unnest(ARRAY['alice', 'bob']) AS id;",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn advance(&mut self, seconds: u64) -> anyhow::Result<()> {
        self.now.fetch_add(seconds, Ordering::SeqCst);
        Ok(())
    }

    async fn committed(
        &self,
    ) -> anyhow::Result<(BTreeMap<String, u64>, BTreeMap<u64, Reservation>)> {
        let stock: Vec<(String, i64)> = sqlx::query_as("SELECT id, stock FROM products")
            .fetch_all(&self.pool)
            .await?;
        let rows: Vec<(i64, String, String, i64, String, i64)> = sqlx::query_as(
            "SELECT id, owner, product, quantity, status, expires_at FROM reservations",
        )
        .fetch_all(&self.pool)
        .await?;
        let reservations = rows
            .into_iter()
            .map(|(id, owner, product, quantity, status, expires_at)| {
                let status = match status.as_str() {
                    "reserved" => Status::Reserved,
                    "confirmed" => Status::Confirmed,
                    "cancelled" => Status::Cancelled,
                    other => anyhow::bail!("unknown reservation status: {other}"),
                };
                Ok((
                    id as u64,
                    Reservation {
                        owner: UserId::restore(owner),
                        product,
                        quantity: quantity as u64,
                        status,
                        expires_at: expires_at as u64,
                    },
                ))
            })
            .collect::<anyhow::Result<_>>()?;
        Ok((
            stock
                .into_iter()
                .map(|(id, stock)| (id, stock as u64))
                .collect(),
            reservations,
        ))
    }
}

// 1 手ごとに DB を読むので、メモリ上の保存先の MBT より本数を減らす
#[quint_run(
    spec = "spec/batch_reservation_test.qnt",
    main = "batchReservationTest",
    step = "batchStep",
    max_samples = 100
)]
fn simulation() -> impl Driver {
    ServiceDriver::new(Postgres::connect())
}
