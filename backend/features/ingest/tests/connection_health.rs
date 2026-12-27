//! Seam 2: connection health per WABA (Data Mode, last event, last poll,
//! last error) and the webhook subscription outcome. Pure domain logic.

use ingest::domain::entities::connection::DataMode;
use ingest::domain::entities::connection_health::{
    HealthIssue, HealthState, IssueCode, POLL_STALE_AFTER_SECS, SubscriptionStatus, WabaHealth,
    assess, waba_ids_in_payload,
};
use ingest::domain::repositories::GraphError;
use ingest::domain::usecases::webhook_mode::subscription_status;

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;

fn health() -> WabaHealth {
    WabaHealth::default()
}

fn issue(code: IssueCode, at: i64) -> Option<HealthIssue> {
    Some(HealthIssue { code, at })
}

#[test]
fn polling_with_a_recent_poll_is_healthy() {
    let h = WabaHealth {
        last_poll_at: Some(NOW - HOUR),
        ..health()
    };
    assert_eq!(assess(DataMode::Polling, &h, NOW), HealthState::Healthy);
}

#[test]
fn polling_without_a_poll_for_too_long_is_stale() {
    let old = WabaHealth {
        last_poll_at: Some(NOW - POLL_STALE_AFTER_SECS - 1),
        ..health()
    };
    assert_eq!(assess(DataMode::Polling, &old, NOW), HealthState::Stale);
    assert_eq!(
        assess(DataMode::Polling, &health(), NOW),
        HealthState::Stale
    );
}

#[test]
fn webhook_mode_waits_for_the_first_event_then_is_healthy() {
    let polled = WabaHealth {
        last_poll_at: Some(NOW - HOUR),
        ..health()
    };
    assert_eq!(
        assess(DataMode::Webhook, &polled, NOW),
        HealthState::AwaitingFirstEvent
    );
    // Webhooks may be quiet for days: an old event is still healthy.
    let quiet = WabaHealth {
        last_event_at: Some(NOW - 30 * 24 * HOUR),
        ..polled
    };
    assert_eq!(assess(DataMode::Webhook, &quiet, NOW), HealthState::Healthy);
    assert_eq!(
        assess(DataMode::TechProvider, &quiet, NOW),
        HealthState::Healthy
    );
}

#[test]
fn a_webhook_error_after_the_last_event_is_failing_until_the_next_event() {
    let h = WabaHealth {
        last_event_at: Some(NOW - 2 * HOUR),
        last_poll_at: Some(NOW),
        last_error: issue(IssueCode::WebhookSignatureInvalid, NOW - HOUR),
        ..health()
    };
    // A later poll does not prove the webhook works again.
    assert_eq!(assess(DataMode::Webhook, &h, NOW), HealthState::Failing);
    let recovered = WabaHealth {
        last_event_at: Some(NOW - 10),
        ..h.clone()
    };
    assert_eq!(
        assess(DataMode::Webhook, &recovered, NOW),
        HealthState::Healthy
    );
    // Back in Polling mode, webhook errors no longer matter.
    assert_eq!(assess(DataMode::Polling, &h, NOW), HealthState::Healthy);
}

#[test]
fn a_webhook_error_before_any_event_is_failing() {
    let h = WabaHealth {
        last_error: issue(IssueCode::WebhookProcessingFailed, NOW - HOUR),
        ..health()
    };
    assert_eq!(assess(DataMode::Webhook, &h, NOW), HealthState::Failing);
}

#[test]
fn a_poll_error_after_the_last_poll_is_failing_in_every_mode() {
    let h = WabaHealth {
        last_event_at: Some(NOW),
        last_poll_at: Some(NOW - 2 * HOUR),
        last_error: issue(IssueCode::TokenRejected, NOW - HOUR),
        ..health()
    };
    assert_eq!(assess(DataMode::Polling, &h, NOW), HealthState::Failing);
    assert_eq!(assess(DataMode::Webhook, &h, NOW), HealthState::Failing);
    let polled_again = WabaHealth {
        last_poll_at: Some(NOW - 10),
        ..h
    };
    assert_eq!(
        assess(DataMode::Polling, &polled_again, NOW),
        HealthState::Healthy
    );
}

#[test]
fn issue_codes_round_trip() {
    for code in IssueCode::ALL {
        assert_eq!(IssueCode::parse(code.as_str()), Some(*code));
    }
    for status in SubscriptionStatus::ALL {
        assert_eq!(SubscriptionStatus::parse(status.as_str()), Some(*status));
    }
    assert_eq!(IssueCode::parse("nope"), None);
}

#[test]
fn latest_issue_wins_when_merging() {
    let mut h = WabaHealth {
        last_error: issue(IssueCode::TokenRejected, NOW - HOUR),
        ..health()
    };
    h.merge_issue(issue(IssueCode::WebhookSignatureInvalid, NOW - 2 * HOUR));
    assert_eq!(h.last_error, issue(IssueCode::TokenRejected, NOW - HOUR));
    h.merge_issue(issue(IssueCode::WebhookSignatureInvalid, NOW));
    assert_eq!(h.last_error, issue(IssueCode::WebhookSignatureInvalid, NOW));
}

#[test]
fn subscription_status_from_the_graph_answer() {
    assert_eq!(
        subscription_status(Some("4001"), "4001", Some(Ok(()))),
        SubscriptionStatus::Subscribed
    );
    // The token's app is not the one receiving webhooks: we never call Meta.
    assert_eq!(
        subscription_status(Some("4002"), "4001", None),
        SubscriptionStatus::TokenFromOtherApp
    );
    assert_eq!(
        subscription_status(Some("4001"), "4001", Some(Err(GraphError::NoAccess))),
        SubscriptionStatus::NotPermitted
    );
    assert_eq!(
        subscription_status(Some("4001"), "4001", Some(Err(GraphError::InvalidToken))),
        SubscriptionStatus::TokenRejected
    );
    assert_eq!(
        subscription_status(
            Some("4001"),
            "4001",
            Some(Err(GraphError::RateLimited {
                retry_after_secs: None
            }))
        ),
        SubscriptionStatus::Failed
    );
    assert_eq!(
        subscription_status(
            None,
            "4001",
            Some(Err(GraphError::Unavailable("down".into())))
        ),
        SubscriptionStatus::Failed
    );
}

#[test]
fn waba_ids_come_from_the_payload_entries() {
    let body = r#"{"object":"whatsapp_business_account","entry":[
        {"id":"102290129340398","changes":[]},
        {"id":102290129340399,"changes":[]},
        {"id":"102290129340398","changes":[]},
        {"id":"not-a-meta-id"}]}"#;
    assert_eq!(
        waba_ids_in_payload(body),
        vec!["102290129340398".to_owned(), "102290129340399".to_owned()]
    );
    assert!(waba_ids_in_payload("not json").is_empty());
    assert!(waba_ids_in_payload(r#"{"object":"page","entry":[{"id":"1"}]}"#).is_empty());
}
