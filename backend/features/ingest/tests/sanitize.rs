//! Seam 2: the allow-list that strips message content and recipient
//! phone numbers from accepted webhook bodies, and pseudonymizes message
//! ids (`wamid`, which often embed the recipient's number). End-to-end proof is in
//! `webhook_privacy.rs`.

use ingest::domain::entities::recipient::PhoneHashKey;
use ingest::domain::usecases::sanitize_webhook::{Pseudonymize, sanitize as sanitize_with};
use serde_json::{Value, json};

/// Fake key, test only.
const KEY: &str = "1:BQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQU=";
const WORKSPACE_ID: &str = "ws-test";

fn key() -> PhoneHashKey {
    PhoneHashKey::parse(KEY).unwrap()
}

fn sanitize(body: &str) -> String {
    let key = key();
    sanitize_with(
        body,
        &Pseudonymize {
            key: &key,
            workspace_id: WORKSPACE_ID,
        },
    )
}

/// Pseudonymized message id, as the sanitizer writes it.
fn wamid(raw: &str) -> Value {
    json!(key().message_id_hash(WORKSPACE_ID, raw))
}

/// `body` as the sanitizer must keep it: every `statuses[].recipient_id`
/// replaced by its country and Recipient Hash, every `statuses[].id`
/// pseudonymized.
fn pseudonymized(mut body: Value) -> Value {
    let key = key();
    for entry in body["entry"].as_array_mut().unwrap() {
        for change in entry["changes"].as_array_mut().unwrap() {
            let statuses = change.get_mut("value").and_then(|v| v.get_mut("statuses"));
            let Some(statuses) = statuses.and_then(Value::as_array_mut) else {
                continue;
            };
            for status in statuses {
                let status = status.as_object_mut().unwrap();
                let id = status["id"].as_str().unwrap().to_owned();
                status.insert("id".into(), wamid(&id));
                let number = status.remove("recipient_id").unwrap();
                let number = number.as_str().unwrap();
                let country = ingest::domain::entities::recipient::recipient_country(number);
                status.insert("recipient_country".into(), json!(country.unwrap()));
                status.insert(
                    "recipient_hash".into(),
                    json!(key.recipient_hash(WORKSPACE_ID, number)),
                );
            }
        }
    }
    body
}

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
fn status_and_template_events_keep_every_field_but_the_number() {
    for name in METADATA_ONLY {
        let body: Value = serde_json::from_str(&fixture(name)).unwrap();

        assert_eq!(sanitized(&body), pseudonymized(body), "{name}");
    }
}

#[test]
fn recipient_number_becomes_country_and_hash() {
    let value = json!({ "statuses": [
        { "id": "wamid.1", "status": "sent", "timestamp": "1", "recipient_id": "5511987654321" },
        { "id": "wamid.2", "status": "sent", "timestamp": "1", "recipient_id": "16505551234" },
        { "id": "wamid.3", "status": "sent", "timestamp": "1", "recipient_id": "5511987654321" },
    ] });

    let out = sanitized(&waba_change("messages", value));

    let statuses = &out["entry"][0]["changes"][0]["value"]["statuses"];
    assert_eq!(statuses[0]["recipient_country"], "BR");
    assert_eq!(statuses[1]["recipient_country"], "US");
    assert!(
        statuses[0]["recipient_hash"]
            .as_str()
            .unwrap()
            .starts_with("1:")
    );
    assert_eq!(statuses[0]["recipient_hash"], statuses[2]["recipient_hash"]);
    assert_ne!(statuses[0]["recipient_hash"], statuses[1]["recipient_hash"]);
    assert_eq!(statuses[0]["id"], wamid("wamid.1"));
    let text = out.to_string();
    assert!(!text.contains("recipient_id"), "{text}");
    assert!(
        !text.contains("987654321") && !text.contains("5551234"),
        "{text}"
    );
}

#[test]
fn unknown_country_is_left_out_but_the_hash_is_kept() {
    let value = json!({ "statuses": [
        { "id": "wamid.1", "status": "sent", "timestamp": "1", "recipient_id": "10005551234" },
    ] });

    let out = sanitized(&waba_change("messages", value));

    let status = &out["entry"][0]["changes"][0]["value"]["statuses"][0];
    assert!(status.get("recipient_country").is_none(), "{status}");
    assert!(status["recipient_hash"].is_string(), "{status}");
    assert!(!out.to_string().contains("5551234"));
}

#[test]
fn incoming_country_and_hash_keys_are_not_trusted() {
    let value = json!({ "statuses": [{ "id": "wamid.1", "status": "sent", "timestamp": "1",
        "recipient_country": "XX", "recipient_hash": "forged" }] });

    let out = sanitize(&waba_change("messages", value).to_string());

    assert!(!out.contains("XX") && !out.contains("forged"), "{out}");
}

#[test]
fn inbound_sender_and_contact_numbers_are_dropped() {
    let value = json!({
        "metadata": { "display_phone_number": "15550783881", "phone_number_id": "106540352242922" },
        "contacts": [{ "profile": { "name": "SECRET" }, "wa_id": "16505551234",
                       "user_id": "US.13491208655302741918" }],
        "messages": [{ "from": "16505551234", "from_user_id": "US.13491208655302741918",
                       "id": "wamid.IN", "timestamp": "1", "type": "text" }] });

    let out = sanitized(&waba_change("messages", value));

    assert_eq!(
        out["entry"][0]["changes"][0]["value"],
        json!({
            "metadata": { "display_phone_number": "15550783881", "phone_number_id": "106540352242922" },
            "messages": [{ "id": wamid("wamid.IN"), "timestamp": "1", "type": "text" }] })
    );
}

/// A wamid is base64 that often holds the recipient's number: it is never
/// kept, only a stable keyed pseudonym (same id -> same value, so dedupe
/// and per-message billing still work).
#[test]
fn message_ids_are_replaced_by_a_stable_keyed_pseudonym() {
    let raw = "wamid.HBgLMTY1MDU1NTEyMzQVAgARGBI5QTNDQTVCM0Q0Q0Q2RTY3RTcA";
    let value = json!({
        "statuses": [
            { "id": raw, "status": "sent", "timestamp": "1" },
            { "id": raw, "status": "delivered", "timestamp": "2" },
            { "id": "wamid.OTHER", "status": "sent", "timestamp": "1" },
            { "id": 12345, "status": "sent", "timestamp": "1" },
        ],
        "messages": [{ "id": raw, "timestamp": "1", "type": "text" }] });

    let out = sanitized(&waba_change("messages", value));

    let v = &out["entry"][0]["changes"][0]["value"];
    let hashed = v["statuses"][0]["id"].as_str().unwrap();
    assert!(hashed.starts_with("1:"), "{hashed}");
    assert_eq!(v["statuses"][1]["id"], hashed);
    assert_eq!(v["messages"][0]["id"], hashed);
    assert_ne!(v["statuses"][2]["id"], hashed);
    assert_eq!(v["statuses"][3]["id"], wamid("12345"));
    let text = out.to_string();
    assert!(!text.contains("wamid.") && !text.contains("HBgL"), "{text}");

    // Keyed per Workspace, and never equal to a Recipient Hash of the same
    // text (domain separation).
    assert_ne!(json!(key().message_id_hash("ws-other", raw)), wamid(raw));
    assert_ne!(json!(key().recipient_hash(WORKSPACE_ID, raw)), wamid(raw));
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
        out.contains(wamid("wamid.1").as_str().unwrap()) && out.contains("marketing"),
        "{out}"
    );
}

#[test]
fn allowed_scalar_key_holding_an_object_is_dropped() {
    let value = json!({ "messages": [{ "id": "wamid.1", "type": { "body": "SECRET" },
        "from": ["SECRET"] }] });

    let out = sanitize(&waba_change("messages", value).to_string());

    assert!(!out.contains("SECRET"), "{out}");
    assert!(out.contains(wamid("wamid.1").as_str().unwrap()), "{out}");
}

#[test]
fn body_that_is_not_a_json_object_keeps_nothing() {
    for body in ["not json SECRET", "\"SECRET\"", "[\"SECRET\"]"] {
        assert_eq!(sanitize(body), "null", "{body}");
    }
}
