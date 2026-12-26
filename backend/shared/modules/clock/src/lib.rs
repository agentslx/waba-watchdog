//! Current time as a port, so time-dependent behavior (trial expiry,
//! schedules, months) is testable with a fake clock.
//!
//! Impls (cargo features):
//! - `system` (default): [`SystemClock`], wall clock.
//! - `fake`: [`FakeClock`], set and advanced by tests. Cheap to clone
//!   (shared state), so a test keeps one handle and gives one to the app.
//!
//! Only the composition root and `data/`/`presentation/` hold a clock.
//! Domain use cases take `now: i64` (Unix seconds) as a plain argument.

#[cfg(feature = "fake")]
mod fake;

use std::sync::Arc;

#[cfg(feature = "fake")]
pub use fake::FakeClock;

pub trait Clock: Send + Sync {
    /// Unix seconds.
    fn now(&self) -> i64;
}

pub type SharedClock = Arc<dyn Clock>;

/// Wall clock.
#[cfg(feature = "system")]
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

#[cfg(feature = "system")]
impl Clock for SystemClock {
    fn now(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or_default()
    }
}

/// One day in seconds.
pub const DAY: i64 = 86_400;
