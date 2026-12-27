//! Seam 3: health counters are atomic per UTC day and read back per day,
//! newest day first.

use std::sync::Arc;

use infra_clock::{DAY, FakeClock};
use infra_db::Db;
use infra_health::{HealthCounters, counters};

/// 2027-01-01T10:00:00Z
const T0: i64 = 1_798_797_600;

fn setup() -> (HealthCounters, FakeClock) {
    let clock = FakeClock::at(T0);
    (
        HealthCounters::new(Db::memory(), Arc::new(clock.clone())),
        clock,
    )
}

#[tokio::test]
async fn counts_add_up_within_a_day() {
    let (health, _) = setup();
    health.incr(counters::JOB_ERROR, 1).await;
    health.incr(counters::JOB_ERROR, 2).await;
    health.incr(counters::DEAD_LETTER, 1).await;

    let days = health.days(1).await.unwrap();

    assert_eq!(days.len(), 1);
    assert_eq!(days[0].day, "2027-01-01");
    assert_eq!(days[0].count(counters::JOB_ERROR), 3);
    assert_eq!(days[0].count(counters::DEAD_LETTER), 1);
    assert_eq!(days[0].count(counters::POLL_ERROR), 0);
}

#[tokio::test]
async fn each_utc_day_has_its_own_counters_newest_first() {
    let (health, clock) = setup();
    health.incr("billing.job_error", 1).await;
    clock.advance(DAY);
    health.incr("billing.job_error", 5).await;
    clock.advance(DAY);

    let days = health.days(3).await.unwrap();

    let summary: Vec<_> = days
        .iter()
        .map(|d| (d.day.as_str(), d.count("billing.job_error")))
        .collect();
    assert_eq!(
        summary,
        vec![("2027-01-03", 0), ("2027-01-02", 5), ("2027-01-01", 1)]
    );
}

#[tokio::test]
async fn concurrent_increments_are_not_lost() {
    let (health, _) = setup();
    let health = Arc::new(health);
    let mut tasks = Vec::new();
    for _ in 0..20 {
        let h = health.clone();
        tasks.push(tokio::spawn(async move {
            h.incr(counters::DELIVERY_FAILED, 1).await;
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    let days = health.days(1).await.unwrap();
    assert_eq!(days[0].count(counters::DELIVERY_FAILED), 20);
}

#[tokio::test]
async fn invalid_counter_names_are_refused() {
    let (health, _) = setup();
    assert!(health.try_incr("Bad Name", 1).await.is_err());
    assert!(health.try_incr("", 1).await.is_err());
    assert!(health.try_incr("ingest.dead_letter", 1).await.is_ok());
}

#[tokio::test]
async fn retention_follows_the_injected_clock_not_the_wall_clock() {
    // 2001: by wall time these rows expired long ago; the clock decides.
    let clock = FakeClock::at(1_000_000_000);
    let health = HealthCounters::new(Db::memory(), Arc::new(clock));
    health.incr(counters::JOB_ERROR, 1).await;
    assert_eq!(
        health.days(1).await.unwrap()[0].count(counters::JOB_ERROR),
        1
    );
}

#[tokio::test]
async fn days_is_capped() {
    let (health, _) = setup();
    assert_eq!(
        health.days(500).await.unwrap().len(),
        infra_health::MAX_DAYS
    );
}
