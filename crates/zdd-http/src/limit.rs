use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

const BURST: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub struct Limiter {
    bytes_per_second: AtomicU64,
    free_at: Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn new(bytes_per_second: Option<u64>) -> Self {
        let limiter = Self::default();
        limiter.set(bytes_per_second);
        limiter
    }

    pub fn set(&self, bytes_per_second: Option<u64>) {
        let wanted = bytes_per_second.unwrap_or(0);
        if self.bytes_per_second.swap(wanted, Ordering::Relaxed) == wanted {
            return;
        }
        *self.free_at.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub async fn take(&self, bytes: usize) {
        let rate = self.bytes_per_second.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let wait_until = {
            let mut free_at = self.free_at.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let start = free_at.map_or(now, |at| at.max(now.checked_sub(BURST).unwrap_or(now)));
            let end = start + Duration::from_secs_f64(bytes as f64 / rate as f64);
            *free_at = Some(end);
            end
        };
        tokio::time::sleep_until(wait_until).await;
    }
}
