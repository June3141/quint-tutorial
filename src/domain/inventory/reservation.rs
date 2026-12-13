#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Reserved,
    Confirmed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reservation {
    pub owner: String,
    pub product: String,
    pub quantity: u64,
    pub status: Status,
    /// この時刻 (秒) 以降は期限切れ。状態は取り置き中のまま残り、販売可能数に数えなくなる
    pub expires_at: u64,
}

impl Reservation {
    /// 取り置き中で、まだ期限が来ていない
    pub fn is_active(&self, now: u64) -> bool {
        self.status == Status::Reserved && now < self.expires_at
    }
}
