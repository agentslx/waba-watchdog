//! Pure normalization of accepted Meta webhook bodies into Observations
//! (edge cases). End-to-end behavior is in `webhook_observations.rs`.

use ingest::domain::usecases::normalize_webhook::normalize;
use serde_json::json;
use shared_entities::observation::{
    MessageStatusKind, Observation, Pricing, Reclassification, TemplateRef,
};

const RECEIVED_AT: i64 = 1_782_999_999;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/meta_webhooks/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn observations(body: &str) -> Vec<Observation> {
    normalize(body, RECEIVED_AT).observations
}

fn only(body: &str) -> Observation {
    let mut all = observations(body);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn waba_change(field: &str, value: serde_json::Value) -> String {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{ "id": "102290129340398", "time": 1782460800,
                    "changes": [{ "field": field, "value": value }] }]
    })
    .to_string()
}

#[test]
fn sent_status_with_pricing() {
    let Observation::MessageStatus(s) = only(&fixture("messages_status_sent_with_pricing")) else {
        panic!("not a message status");
    };
    assert_eq!(s.waba_id, "102290129340398");
    assert_eq!(s.phone_number_id.as_deref(), Some("106540352242922"));
    assert_eq!(
        s.wamid,
        "wamid.HBgLMTY1MDU1NTEyMzQVAgARGBI5QTNDQTVCM0Q0Q0Q2RTY3RTcA"
    );
    assert_eq!(s.status, MessageStatusKind::Sent);
    assert_eq!(s.timestamp, 1_782_460_800);
    // Raw Meta body: the number is not read here, only the sanitizer's output.
    assert_eq!((s.recipient_country, s.recipient_hash), (None, None));
    assert_eq!(
        s.pricing,
        Some(Pricing {
            pricing_model: Some("PMP".into()),
            category: Some("marketing".into()),
            pricing_type: Some("regular".into()),
            subtype: None,
            billable: Some(true),
        })
    );
    assert!(s.errors.is_empty());
}

#[test]
fn one_observation_per_status_in_a_batch() {
    let all = observations(&fixture("messages_status_delivered_and_read"));
    let kinds: Vec<MessageStatusKind> = all
        .iter()
        .map(|o| match o {
            Observation::MessageStatus(s) => s.status,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [MessageStatusKind::Delivered, MessageStatusKind::Read]
    );
}

#[test]
fn frequency_cap_failure_keeps_error_code() {
    let Observation::MessageStatus(s) = only(&fixture("messages_status_failed_frequency_cap"))
    else {
        panic!("not a message status");
    };
    assert_eq!(s.status, MessageStatusKind::Failed);
    assert_eq!(s.errors[0].code, 131049);
    assert!(
        s.errors[0]
            .title
            .as_deref()
            .unwrap()
            .contains("healthy ecosystem")
    );
    assert!(s.is_frequency_cap_failure());
    assert!(s.pricing.is_none());
}

#[test]
fn new_pricing_type_and_subtype_without_billable() {
    let body = waba_change(
        "messages",
        json!({
            "messaging_product": "whatsapp",
            "metadata": { "phone_number_id": "106540352242922" },
            "statuses": [{
                "id": "wamid.A", "status": "delivered", "timestamp": 1782460805,
                "recipient_country": "BR", "recipient_hash": "1:00ff",
                "pricing": { "pricing_model": "PMP", "category": "service",
                             "type": "free_customer_service", "subtype": "free_tier" }
            }]
        }),
    );
    let Observation::MessageStatus(s) = only(&body) else {
        panic!()
    };
    assert_eq!(s.recipient_country.as_deref(), Some("BR"));
    assert_eq!(s.recipient_hash.as_deref(), Some("1:00ff"));
    let pricing = s.pricing.unwrap();
    assert_eq!(
        pricing.pricing_type.as_deref(),
        Some("free_customer_service")
    );
    assert_eq!(pricing.subtype.as_deref(), Some("free_tier"));
    assert_eq!(pricing.billable, None);
    assert_eq!(s.timestamp, 1_782_460_805);
}

#[test]
fn impending_reclassification_uses_correct_category() {
    let Observation::TemplateCategoryUpdate(u) =
        only(&fixture("template_category_update_impending"))
    else {
        panic!()
    };
    assert_eq!(
        u.template,
        TemplateRef {
            waba_id: "102290129340398".into(),
            template_id: "1234567890123456789".into(),
            name: Some("order_confirmation".into()),
            language: Some("en_US".into()),
        }
    );
    assert_eq!(u.observed_at, 1_782_460_800);
    assert_eq!(
        u.reclassification,
        Reclassification::Impending {
            current_category: "UTILITY".into(),
            correct_category: "MARKETING".into(),
            applies_at: None,
        }
    );
}

#[test]
fn impending_reclassification_keeps_update_timestamp() {
    let body = waba_change(
        "template_category_update",
        json!({ "message_template_id": 42, "message_template_name": "t",
                "message_template_language": "en", "new_category": "UTILITY",
                "correct_category": "MARKETING", "category_update_timestamp": 1782547200 }),
    );
    let Observation::TemplateCategoryUpdate(u) = only(&body) else {
        panic!()
    };
    assert!(matches!(
        u.reclassification,
        Reclassification::Impending {
            applies_at: Some(1_782_547_200),
            ..
        }
    ));
}

#[test]
fn applied_reclassification_with_and_without_previous_category() {
    let Observation::TemplateCategoryUpdate(u) = only(&fixture("template_category_update_applied"))
    else {
        panic!()
    };
    assert_eq!(
        u.reclassification,
        Reclassification::Applied {
            previous_category: Some("UTILITY".into()),
            new_category: "MARKETING".into(),
        }
    );

    let Observation::TemplateCategoryUpdate(u) = only(&fixture(
        "template_category_update_applied_without_previous",
    )) else {
        panic!()
    };
    assert_eq!(u.template.template_id, "9007199254740993");
    assert_eq!(
        u.reclassification,
        Reclassification::Applied {
            previous_category: None,
            new_category: "MARKETING".into(),
        }
    );
}

#[test]
fn template_ids_beyond_53_bits_stay_exact_as_number_or_string() {
    for id in [
        json!(18446744073709551615u64),
        json!("18446744073709551615"),
    ] {
        let body = waba_change(
            "message_template_quality_update",
            json!({ "message_template_id": id, "previous_quality_score": "GREEN",
                    "new_quality_score": "RED" }),
        );
        let Observation::TemplateQualityUpdate(u) = only(&body) else {
            panic!()
        };
        assert_eq!(u.template.template_id, "18446744073709551615");
    }
}

#[test]
fn template_quality_update() {
    let Observation::TemplateQualityUpdate(u) = only(&fixture("message_template_quality_update"))
    else {
        panic!()
    };
    assert_eq!(u.template.template_id, "1234567890123456789");
    assert_eq!(u.previous_quality_score.as_deref(), Some("GREEN"));
    assert_eq!(u.new_quality_score, "YELLOW");
    assert_eq!(u.observed_at, 1_782_468_000);
}

#[test]
fn phone_quality_update() {
    let Observation::PhoneQualityUpdate(u) = only(&fixture("phone_number_quality_update")) else {
        panic!()
    };
    assert_eq!(u.waba_id, "102290129340398");
    assert_eq!(u.display_phone_number, "15550783881");
    assert_eq!(u.event, "DOWNGRADE");
    assert_eq!(u.current_limit.as_deref(), Some("TIER_1K"));
    assert_eq!(u.observed_at, 1_782_464_400);
}

#[test]
fn phone_quality_limit_as_number_or_tier_string() {
    let body = waba_change(
        "phone_number_quality_update",
        json!({ "display_phone_number": "1555", "event": "ONBOARDING",
                "max_daily_conversations_per_business": 2000 }),
    );
    let Observation::PhoneQualityUpdate(u) = only(&body) else {
        panic!()
    };
    assert_eq!(
        u.max_daily_conversations_per_business.as_deref(),
        Some("2000")
    );
}

#[test]
fn missing_entry_time_falls_back_to_received_at() {
    let body = json!({ "object": "whatsapp_business_account", "entry": [{ "id": "1",
        "changes": [{ "field": "phone_number_quality_update",
                      "value": { "display_phone_number": "1555", "event": "FLAGGED" } }] }] })
    .to_string();
    let Observation::PhoneQualityUpdate(u) = only(&body) else {
        panic!()
    };
    assert_eq!(u.observed_at, RECEIVED_AT);
}

#[test]
fn unknown_fields_values_and_entry_types_are_skipped_not_fatal() {
    let body = json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "102290129340398", "time": 1782460800, "brand_new_entry_field": true,
            "changes": [
                { "field": "account_update", "value": { "event": "PARTNER_ADDED" } },
                { "field": "messages", "value": {
                    "metadata": { "phone_number_id": "1065" },
                    "messages": [{ "from": "1650", "id": "wamid.IN", "type": "text" }],
                    "statuses": [
                        { "id": "wamid.P", "status": "playing", "timestamp": "1" },
                        { "id": "wamid.B", "status": "sent" },
                        { "id": "wamid.OK", "status": "read", "timestamp": "2",
                          "new_meta_field": { "x": 1 } }
                    ] } },
                { "field": "message_template_quality_update", "value": { "oops": 1 } }
            ]
        }]
    })
    .to_string();

    let normalized = normalize(&body, RECEIVED_AT);

    assert_eq!(normalized.observations.len(), 1);
    let Observation::MessageStatus(s) = &normalized.observations[0] else {
        panic!()
    };
    assert_eq!(s.wamid, "wamid.OK");
    // account_update, unknown status, status without timestamp, bad template quality.
    assert_eq!(normalized.skipped.len(), 4, "{:?}", normalized.skipped);
}

#[test]
fn body_that_is_not_a_waba_payload_yields_nothing() {
    for body in ["not json", "[]", r#"{"object":"page","entry":[]}"#, "{}"] {
        let normalized = normalize(body, RECEIVED_AT);
        assert!(normalized.observations.is_empty(), "{body}");
        assert_eq!(normalized.skipped.len(), 1, "{body}");
    }
}

#[test]
fn natural_keys_identify_the_same_fact() {
    let sent = only(&fixture("messages_status_sent_with_pricing"));
    let delivered = &observations(&fixture("messages_status_delivered_and_read"))[0];
    assert_ne!(sent.natural_key(), delivered.natural_key());
    assert_eq!(
        sent.natural_key(),
        only(&fixture("messages_status_sent_with_pricing")).natural_key()
    );
    assert_eq!(sent.event_type(), "observation.message_status");
}
