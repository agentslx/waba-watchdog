//! Seam 2: Coverage Watermark per (WABA, data kind) and the poll skip
//! rules. A routine poll is skipped only when a push Data Mode already
//! delivers that data (Meta pushed it to us before, the push path is
//! healthy) and the watermark is recent; the daily Safety Poll always runs.
//! Pure domain logic.

use ingest::domain::entities::connection::DataMode;
use ingest::domain::entities::connection_health::{
    HealthIssue, IssueCode, SubscriptionStatus, WabaHealth,
};
use ingest::domain::entities::coverage_watermark::{
    COVERAGE_MAX_AGE_SECS, CoverageMarks, CoverageWatermark, DataKind, PollRun, PushMark,
    poll_needed, push_healthy, pushed_kinds,
};
use ingest::domain::usecases::normalize_webhook::normalize;
use ingest::domain::usecases::poll_templates::poll_run;

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;

fn push(source: DataMode, event_at: i64, received_at: i64) -> Option<PushMark> {
    Some(PushMark {
        source,
        last_event_at: event_at,
        received_at,
    })
}

fn watermark(last_event_at: Option<i64>, covered_until: i64) -> CoverageWatermark {
    CoverageWatermark {
        source: DataMode::Webhook,
        covered_until,
        last_event_at,
    }
}

fn healthy() -> WabaHealth {
    WabaHealth {
        last_event_at: Some(NOW - HOUR),
        last_poll_at: Some(NOW - 2 * HOUR),
        last_error: None,
        subscription: Some((SubscriptionStatus::Subscribed, NOW - 30 * 24 * HOUR)),
    }
}

#[test]
fn no_marks_no_watermark() {
    assert_eq!(CoverageMarks::default().watermark(), None);
}

#[test]
fn a_poll_covers_up_to_the_poll_time() {
    let marks = CoverageMarks {
        push: None,
        polled_at: Some(NOW),
    };
    assert_eq!(
        marks.watermark(),
        Some(CoverageWatermark {
            source: DataMode::Polling,
            covered_until: NOW,
            last_event_at: None,
        })
    );
}

#[test]
fn the_latest_source_wins_and_the_last_event_is_kept() {
    // Webhook after the poll: covered until the webhook arrived.
    let marks = CoverageMarks {
        push: push(DataMode::Webhook, NOW - 60, NOW),
        polled_at: Some(NOW - HOUR),
    };
    assert_eq!(
        marks.watermark(),
        Some(CoverageWatermark {
            source: DataMode::Webhook,
            covered_until: NOW,
            last_event_at: Some(NOW - 60),
        })
    );
    // Poll after the webhook (Safety Poll): the poll covers further.
    let marks = CoverageMarks {
        push: push(DataMode::TechProvider, NOW - 3 * HOUR, NOW - 2 * HOUR),
        polled_at: Some(NOW),
    };
    assert_eq!(
        marks.watermark(),
        Some(CoverageWatermark {
            source: DataMode::Polling,
            covered_until: NOW,
            last_event_at: Some(NOW - 3 * HOUR),
        })
    );
}

#[test]
fn the_safety_poll_always_runs() {
    let covered = watermark(Some(NOW - HOUR), NOW - HOUR);
    for mode in [DataMode::Polling, DataMode::Webhook, DataMode::TechProvider] {
        assert!(poll_needed(
            PollRun::Safety,
            mode,
            true,
            Some(&covered),
            NOW
        ));
    }
}

#[test]
fn polling_mode_never_skips_a_routine_poll() {
    let covered = watermark(Some(NOW - HOUR), NOW - HOUR);
    assert!(poll_needed(
        PollRun::Routine,
        DataMode::Polling,
        true,
        Some(&covered),
        NOW
    ));
}

#[test]
fn a_push_mode_skips_a_routine_poll_when_covered() {
    let covered = watermark(Some(NOW - 10 * 24 * HOUR), NOW - HOUR);
    for mode in [DataMode::Webhook, DataMode::TechProvider] {
        assert!(!poll_needed(
            PollRun::Routine,
            mode,
            true,
            Some(&covered),
            NOW
        ));
    }
}

#[test]
fn routine_polls_run_until_meta_pushed_that_data_once() {
    // Webhook mode, but no template_category_update ever arrived: the
    // field may not be subscribed in the user's app.
    let polled_only = watermark(None, NOW - HOUR);
    assert!(poll_needed(
        PollRun::Routine,
        DataMode::Webhook,
        true,
        Some(&polled_only),
        NOW
    ));
    assert!(poll_needed(
        PollRun::Routine,
        DataMode::Webhook,
        true,
        None,
        NOW
    ));
}

#[test]
fn an_old_watermark_does_not_cover() {
    // The Safety Poll failed and nothing was pushed for over a day.
    let old = watermark(Some(NOW - 5 * 24 * HOUR), NOW - COVERAGE_MAX_AGE_SECS - 1);
    assert!(poll_needed(
        PollRun::Routine,
        DataMode::Webhook,
        true,
        Some(&old),
        NOW
    ));
    let edge = watermark(Some(NOW - 5 * 24 * HOUR), NOW - COVERAGE_MAX_AGE_SECS);
    assert!(!poll_needed(
        PollRun::Routine,
        DataMode::Webhook,
        true,
        Some(&edge),
        NOW
    ));
}

#[test]
fn an_unhealthy_push_path_does_not_cover() {
    let covered = watermark(Some(NOW - HOUR), NOW - HOUR);
    assert!(poll_needed(
        PollRun::Routine,
        DataMode::Webhook,
        false,
        Some(&covered),
        NOW
    ));
}

#[test]
fn push_health_needs_events_no_later_issue_and_a_working_subscription() {
    assert!(push_healthy(DataMode::Webhook, &healthy(), NOW));
    assert!(push_healthy(DataMode::TechProvider, &healthy(), NOW));
    assert!(
        !push_healthy(DataMode::Polling, &healthy(), NOW),
        "no push path"
    );

    let never = WabaHealth {
        last_event_at: None,
        ..healthy()
    };
    assert!(!push_healthy(DataMode::Webhook, &never, NOW));

    let bad_signature = WabaHealth {
        last_error: Some(HealthIssue {
            code: IssueCode::WebhookSignatureInvalid,
            at: NOW - 60,
        }),
        ..healthy()
    };
    assert!(!push_healthy(DataMode::Webhook, &bad_signature, NOW));

    let unsubscribed = WabaHealth {
        subscription: Some((SubscriptionStatus::NotPermitted, NOW - HOUR)),
        ..healthy()
    };
    assert!(!push_healthy(DataMode::Webhook, &unsubscribed, NOW));

    // The user subscribed their app themselves (no attempt recorded).
    let no_attempt = WabaHealth {
        subscription: None,
        ..healthy()
    };
    assert!(push_healthy(DataMode::Webhook, &no_attempt, NOW));
}

#[test]
fn jobs_map_to_safety_and_routine_runs() {
    assert_eq!(poll_run("poll-templates"), Some(PollRun::Safety));
    assert_eq!(poll_run("poll-templates-month-end"), Some(PollRun::Routine));
    assert_eq!(poll_run("end-expired-trials"), None);
}

#[test]
fn pushed_kinds_name_each_waba_once_with_its_latest_event() {
    let body = r#"{"object":"whatsapp_business_account","entry":[
        {"id":"1001","time":1800000000,"changes":[{"field":"template_category_update","value":{"message_template_id":1,"message_template_name":"a","message_template_language":"en","new_category":"MARKETING","correct_category":"UTILITY"}}]},
        {"id":"1001","time":1800000100,"changes":[{"field":"template_category_update","value":{"message_template_id":2,"message_template_name":"b","message_template_language":"en","previous_category":"UTILITY","new_category":"MARKETING"}}]},
        {"id":"1002","time":1800000050,"changes":[{"field":"message_template_quality_update","value":{"message_template_id":3,"message_template_name":"c","message_template_language":"en","previous_quality_score":"GREEN","new_quality_score":"YELLOW"}}]}
    ]}"#;
    let normalized = normalize(body, NOW);
    assert_eq!(
        pushed_kinds(&normalized.observations),
        vec![("1001".to_owned(), DataKind::TemplateCategory, 1_800_000_100)]
    );
    assert_eq!(DataKind::TemplateCategory.as_str(), "template_category");
}
