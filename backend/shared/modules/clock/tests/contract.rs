//! Seam 3: both clocks report Unix seconds; the fake moves only on demand.

use std::sync::Arc;

use infra_clock::{Clock, DAY, FakeClock, SharedClock, SystemClock};

#[test]
fn system_clock_reports_unix_seconds_of_now() {
    let now = SystemClock.now();
    // between 2025-01-01 and 2100-01-01
    assert!(now > 1_735_689_600 && now < 4_102_444_800, "{now}");
}

#[test]
fn fake_clock_stays_put_until_moved() {
    let clock = FakeClock::at(1_767_225_600);
    assert_eq!(clock.now(), 1_767_225_600);
    assert_eq!(clock.now(), 1_767_225_600);
}

#[test]
fn fake_clock_handles_share_time() {
    let clock = FakeClock::at(1_000);
    let app_side: SharedClock = Arc::new(clock.clone());
    clock.advance(14 * DAY);
    assert_eq!(app_side.now(), 1_000 + 14 * DAY);
    clock.set(5);
    assert_eq!(app_side.now(), 5);
}
