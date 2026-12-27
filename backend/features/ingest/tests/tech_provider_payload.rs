//! Seam 2: splitting a webhook of the product's own Meta app (Tech
//! Provider) into one payload per Meta App Connection.

use ingest::domain::entities::tech_provider::{ProductApp, SignupCode, split_by_waba};
use serde_json::{Value, json};

fn entry(id: Value, n: u64) -> Value {
    json!({ "id": id, "changes": [{ "field": "account_update", "value": { "n": n } }] })
}

fn body(entries: Vec<Value>) -> String {
    json!({ "object": "whatsapp_business_account", "entry": entries }).to_string()
}

fn ids(parts: &[(String, Value)]) -> Vec<&str> {
    parts.iter().map(|(id, _)| id.as_str()).collect()
}

#[test]
fn entries_keep_their_order_and_waba_id() {
    let parts = split_by_waba(&body(vec![
        entry(json!("1002"), 1),
        entry(json!("1001"), 2),
        entry(json!("1002"), 3),
    ]));
    assert_eq!(ids(&parts), vec!["1002", "1001", "1002"]);
    assert_eq!(parts[2].1["changes"][0]["value"]["n"], 3);
}

#[test]
fn numeric_ids_are_read_as_strings_and_bad_entries_are_skipped() {
    let parts = split_by_waba(&body(vec![
        entry(json!(1001), 1),
        entry(json!("abc"), 2),
        entry(json!(null), 3),
        json!("not an object"),
    ]));
    assert_eq!(ids(&parts), vec!["1001"]);
}

#[test]
fn other_objects_and_non_json_give_nothing() {
    let page = json!({ "object": "page", "entry": [entry(json!("1001"), 1)] }).to_string();
    assert!(split_by_waba(&page).is_empty());
    assert!(split_by_waba("not json").is_empty());
}

#[test]
fn a_part_is_rebuilt_as_a_webhook_body_stable_across_retries() {
    let original = body(vec![entry(json!("1001"), 1), entry(json!("1002"), 2)]);
    let parts = split_by_waba(&original);
    let one = ingest::domain::entities::tech_provider::payload_of(&[parts[0].1.clone()]);
    let again = ingest::domain::entities::tech_provider::payload_of(&[split_by_waba(&original)[0]
        .1
        .clone()]);
    assert_eq!(one, again);
    let v: Value = serde_json::from_str(&one).unwrap();
    assert_eq!(v["object"], "whatsapp_business_account");
    assert_eq!(v["entry"].as_array().unwrap().len(), 1);
    assert_eq!(v["entry"][0]["id"], "1001");
}

#[test]
fn signup_codes_are_trimmed_visible_ascii() {
    assert!(SignupCode::parse("  AQBx-code_123  ").is_some());
    assert!(SignupCode::parse("").is_none());
    assert!(SignupCode::parse("has space").is_none());
    assert!(SignupCode::parse(&"a".repeat(4097)).is_none());
}

#[test]
fn product_verify_token_is_checked_by_hash() {
    let app = ProductApp::new("5001", "fake-secret-0000000001", "fake-verify-token");
    assert!(app.verify_token_matches("fake-verify-token"));
    assert!(!app.verify_token_matches("fake-verify-tokem"));
    assert!(!app.verify_token_matches(""));
}
