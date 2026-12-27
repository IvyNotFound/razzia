use chrono::{DateTime, Utc};

/// Heure murale, injectable pour les tests. Les attentes passent par `tokio::time`.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
