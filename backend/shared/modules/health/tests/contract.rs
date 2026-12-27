//! Seam 3: health counters are atomic per UTC day and read back per day,
//! newest day first.

use std::sync::Arc;

use infra_clock::{DAY, FakeClock};
use infra_db::Db;
use infra_health::{HealthCounters, counters};

/// 2027-01-01T10:00:00Z
const T0: i64 = 1_798_797_600;

fn setup(db: Db) -> (HealthCounters, FakeClock) {
    let clock = FakeClock::at(T0);
    (HealthCounters::new(db, Arc::new(clock.clone())), clock)
}

async fn counts_add_up_within_a_day(db: Db) {
    let (health, _) = setup(db);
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

async fn each_utc_day_has_its_own_counters_newest_first(db: Db) {
    let (health, clock) = setup(db);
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

async fn concurrent_increments_are_not_lost(db: Db) {
    let (health, _) = setup(db);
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

async fn invalid_counter_names_are_refused(db: Db) {
    let (health, _) = setup(db);
    assert!(health.try_incr("Bad Name", 1).await.is_err());
    assert!(health.try_incr("", 1).await.is_err());
    assert!(health.try_incr("example.dead_letter", 1).await.is_ok());
}

async fn retention_follows_the_injected_clock_not_the_wall_clock(db: Db) {
    // 2001: by wall time these rows expired long ago; the clock decides.
    let clock = FakeClock::at(1_000_000_000);
    let health = HealthCounters::new(db, Arc::new(clock));
    health.incr(counters::JOB_ERROR, 1).await;
    assert_eq!(
        health.days(1).await.unwrap()[0].count(counters::JOB_ERROR),
        1
    );
}

async fn days_is_capped(db: Db) {
    let (health, _) = setup(db);
    assert_eq!(
        health.days(500).await.unwrap().len(),
        infra_health::MAX_DAYS
    );
}

infra_db::contract_suite!(
    counts_add_up_within_a_day,
    each_utc_day_has_its_own_counters_newest_first,
    concurrent_increments_are_not_lost,
    invalid_counter_names_are_refused,
    retention_follows_the_injected_clock_not_the_wall_clock,
    days_is_capped,
);
