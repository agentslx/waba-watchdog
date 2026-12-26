//! Seam 2: the allow-list that strips message content from accepted
//! webhook bodies. End-to-end proof is in `webhook_privacy.rs`.

use ingest::domain::usecases::sanitize_webhook::sanitize;
use serde_json::{Value, json};

/// Fixtures that carry metadata only: sanitizing keeps all of it.
const METADATA_ONLY: &[&str] = &[
    "messages_status_sent_with_pricing",
    "messages_status_delivered_and_read",
    "messages_status_failed_frequency_cap",
    "messages_status_read_without_delivered_free_tier",
    "template_category_update_impending",
    "template_category_update_applied",
    "template_category_update_applied_without_previous",
    "phone_number_quality_update",
    "message_template_quality_update",
];

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/meta_webhooks/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn sanitized(body: &Value) -> Value {
    serde_json::from_str(&sanitize(&body.to_string())).unwrap()
}

fn waba_change(field: &str, value: Value) -> Value {
    json!({ "object": "whatsapp_business_account", "entry": [{ "id": "102290129340398",
        "time": 1782460800, "changes": [{ "field": field, "value": value }] }] })
}

#[test]
fn status_and_template_events_keep_every_field() {
    for name in METADATA_ONLY {
        let body: Value = serde_json::from_str(&fixture(name)).unwrap();

        assert_eq!(sanitized(&body), body, "{name}");
    }
}

#[test]
fn template_ids_above_2_pow_53_keep_every_digit() {
    let body = r#"{"object":"whatsapp_business_account","entry":[{"id":"1","changes":[{"field":"template_category_update","value":{"message_template_id":1234567890123456789,"new_category":"UTILITY"}}]}]}"#;

    assert!(sanitize(body).contains("1234567890123456789"));
}

#[test]
fn template_status_update_keeps_its_event_fields() {
    let value = json!({ "event": "PAUSED", "message_template_id": 806312974732579u64,
        "message_template_name": "order_update", "message_template_language": "en_US",
        "message_template_category": "UTILITY", "reason": null,
        "other_info": { "title": "FIRST_PAUSE", "description": "Paused for 3 hours" } });
    let body = waba_change("message_template_status_update", value);

    assert_eq!(sanitized(&body), body);
}

#[test]
fn unknown_change_field_keeps_only_its_name() {
    let body = waba_change(
        "account_update",
        json!({ "event": "PARTNER_ADDED", "x": "y" }),
    );

    assert_eq!(
        sanitized(&body),
        json!({ "object": "whatsapp_business_account", "entry": [{
            "id": "102290129340398", "time": 1782460800,
            "changes": [{ "field": "account_update" }] }] })
    );
}

#[test]
fn unknown_keys_are_dropped_at_every_level() {
    let body = json!({ "object": "whatsapp_business_account", "extra": "SECRET",
        "entry": [{ "id": "1", "extra": "SECRET", "changes": [{ "field": "messages", "extra": "SECRET",
            "value": { "extra": "SECRET", "statuses": [{ "id": "wamid.1", "status": "sent",
                "timestamp": "1", "biz_opaque_callback_data": "SECRET",
                "pricing": { "category": "marketing", "extra": "SECRET" } }] } }] }] });

    let out = sanitize(&body.to_string());

    assert!(!out.contains("SECRET"), "{out}");
    assert!(
        out.contains("wamid.1") && out.contains("marketing"),
        "{out}"
    );
}

#[test]
fn allowed_scalar_key_holding_an_object_is_dropped() {
    let value = json!({ "messages": [{ "id": "wamid.1", "type": { "body": "SECRET" },
        "from": ["SECRET"] }] });

    let out = sanitize(&waba_change("messages", value).to_string());

    assert!(!out.contains("SECRET"), "{out}");
    assert!(out.contains("wamid.1"), "{out}");
}

#[test]
fn body_that_is_not_a_json_object_keeps_nothing() {
    for body in ["not json SECRET", "\"SECRET\"", "[\"SECRET\"]"] {
        assert_eq!(sanitize(body), "null", "{body}");
    }
}
