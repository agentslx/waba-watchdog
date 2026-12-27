//! Seam 1: domains bump health counters with the shared helper
//! (`infra_health::HealthCounters`); the admin health view lists them per
//! UTC day, plus the AWS free-tier section (not connected yet).

mod common;

use std::sync::Arc;

use common::{ADMIN, app};
use infra_clock::DAY;
use infra_health::{HealthCounters, counters};
use serde_json::json;

#[tokio::test]
async fn health_view_lists_counters_per_day() {
    let app = app();
    let health = HealthCounters::new(app.db.clone(), Arc::new(app.clock.clone()));
    health.incr(counters::DEAD_LETTER, 2).await;
    app.clock.advance(DAY);
    health.incr(counters::JOB_ERROR, 1).await;
    health.incr("example.poll_error", 4).await;

    let res = app.get("/admin/health?days=3", Some(ADMIN)).await;

    assert_eq!(res.status, 200, "{}", res.body);
    let days = res.body["days"].as_array().unwrap();
    assert_eq!(days.len(), 3);
    assert_eq!(days[0]["day"], "2027-01-02");
    assert_eq!(
        days[0]["counters"],
        json!({"example.poll_error": 4, "job_error": 1})
    );
    assert_eq!(days[1]["day"], "2027-01-01");
    assert_eq!(days[1]["counters"], json!({"dead_letter": 2}));
    assert_eq!(days[2]["counters"], json!({}));

    // Well-known counters always listed (zero rows still show), then the rest.
    let names: Vec<_> = res.body["counters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            "delivery_failed",
            "dead_letter",
            "job_error",
            "poll_error",
            "event_error",
            "example.poll_error"
        ]
    );
    assert_eq!(
        res.body["aws_free_tier"],
        json!({"status": "not_connected", "services": []})
    );
    // Nothing feeds dead letters yet (SQS DLQ depth is not read): the view
    // says so instead of showing a reassuring 0.
    assert_eq!(res.body["not_connected"], json!(["dead_letter"]));
}

#[tokio::test]
async fn default_is_seven_days_and_bad_days_are_refused() {
    let app = app();
    let res = app.get("/admin/health", Some(ADMIN)).await;
    assert_eq!(res.body["days"].as_array().unwrap().len(), 7);
    for bad in ["0", "32", "x"] {
        let res = app
            .get(&format!("/admin/health?days={bad}"), Some(ADMIN))
            .await;
        assert_eq!(res.status, 400, "{bad}");
        assert_eq!(res.body["code"], "invalid_query");
    }
}
