//! Seam 2: what replaces a recipient's phone number: its country and a
//! keyed Recipient Hash. End-to-end proof is in `webhook_privacy.rs`.

use ingest::domain::entities::recipient::{PhoneHashKey, recipient_country};

/// Fake keys, test only (base64 of 32 bytes).
const KEY_1: &str = "1:AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=";
const KEY_2: &str = "2:AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM=";

fn key(s: &str) -> PhoneHashKey {
    PhoneHashKey::parse(s).unwrap()
}

#[test]
fn country_comes_from_the_number() {
    assert_eq!(recipient_country("16505551234").as_deref(), Some("US"));
    assert_eq!(recipient_country("5511987654321").as_deref(), Some("BR"));
    assert_eq!(recipient_country("6281234567890").as_deref(), Some("ID"));
    assert_eq!(recipient_country("84912345678").as_deref(), Some("VN"));
    assert_eq!(recipient_country("+447400123456").as_deref(), Some("GB"));
}

#[test]
fn country_is_none_when_not_certain() {
    // Shared +1 code with an invalid area code: never guess US.
    for number in ["10005551234", "999123", "", "abc", "1203631234567890123"] {
        assert_eq!(recipient_country(number), None, "{number}");
    }
}

#[test]
fn hash_is_stable_per_workspace_and_ignores_the_plus() {
    let k = key(KEY_1);

    let a = k.recipient_hash("ws-1", "16505551234");

    assert_eq!(a, k.recipient_hash("ws-1", "16505551234"));
    assert_eq!(a, k.recipient_hash("ws-1", "+16505551234"));
    assert_ne!(a, k.recipient_hash("ws-1", "16505551235"));
}

#[test]
fn hash_differs_between_workspaces() {
    let k = key(KEY_1);

    assert_ne!(
        k.recipient_hash("ws-1", "16505551234"),
        k.recipient_hash("ws-2", "16505551234")
    );
}

#[test]
fn hash_names_its_key_version_and_hides_the_number() {
    let h = key(KEY_2).recipient_hash("ws-1", "16505551234");

    let (version, digest) = h.split_once(':').unwrap();
    assert_eq!(version, "2");
    assert_eq!(digest.len(), 32);
    assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(!h.contains("5551234"));
    assert_ne!(h, key(KEY_1).recipient_hash("ws-1", "16505551234"));
}

#[test]
fn key_must_be_versioned_and_at_least_32_bytes() {
    for bad in [
        "",
        "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=",
        "x:AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=",
        "1:not base64!",
        "1:AgICAgICAgICAgICAgICAgICAgI=",
    ] {
        assert!(PhoneHashKey::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn key_debug_never_shows_the_secret() {
    let shown = format!("{:?}", key(KEY_1));

    assert!(!shown.contains("AgIC"), "{shown}");
    assert!(shown.contains('1'), "{shown}");
}
