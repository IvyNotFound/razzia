use chrono::{DateTime, Utc};

/// Wall clock, replaceable in tests. Waits go through `tokio::time`.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
