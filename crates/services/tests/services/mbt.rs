//! サービスをメモリ上の保存先で spec と照合する。SQL とロックは照合しない (ルートの PostgreSQL の MBT が見る)
use std::collections::BTreeMap;

use quint_connect::quint_run;
use stock_reservation_domain::inventory::Reservation;

use crate::fake::FakeInventory;
use driver::{Backend, ServiceDriver};

// spec の状態の型はドメインの MBT と同じものを使う。別に持つと、spec に足した変数を片方だけ受け損ねる
#[path = "mbt_driver.rs"]
mod driver;
#[path = "../../../domain/tests/mbt/spec.rs"]
mod spec;

#[derive(Default)]
struct Fake(FakeInventory);

impl Backend for Fake {
    type UnitOfWork = FakeInventory;
    type Reader = FakeInventory;

    fn unit_of_work(&self) -> FakeInventory {
        self.0.clone()
    }

    fn reader(&self) -> FakeInventory {
        self.0.clone()
    }

    async fn reset(&mut self) -> anyhow::Result<()> {
        self.0.reset();
        Ok(())
    }

    async fn advance(&mut self, seconds: u64) -> anyhow::Result<()> {
        self.0.advance(seconds);
        Ok(())
    }

    async fn committed(
        &self,
    ) -> anyhow::Result<(BTreeMap<String, u64>, BTreeMap<u64, Reservation>)> {
        Ok(self.0.committed())
    }
}

#[quint_run(
    spec = "../../spec/batch_reservation_test.qnt",
    main = "batchReservationTest",
    step = "batchStep",
    max_samples = 400
)]
fn simulation() -> impl Driver {
    ServiceDriver::new(async { Fake::default() })
}
