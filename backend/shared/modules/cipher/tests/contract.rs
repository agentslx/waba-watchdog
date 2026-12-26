//! Seam 3: cipher contract (AES-256-GCM envelope, `Keyring`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use infra_cipher::{Aad, Cipher, Error, Keyring, Sealed};

// Fake test keys (32 bytes each, base64).
const KEY_V1: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const KEY_V2: &str = "2:AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=";
const OTHER_V1: &str = "1:CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk=";

fn aad() -> Aad {
    Aad::new(&["ws-1", "conn-1", "app_secret"])
}

fn keyring(spec: &str) -> Keyring {
    Keyring::parse(spec).unwrap()
}

#[test]
fn opens_what_it_sealed() {
    let cipher = keyring(KEY_V1);
    let sealed = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    assert_eq!(cipher.open(&sealed, &aad()).unwrap(), b"fake-app-secret");
}

#[test]
fn ciphertext_does_not_contain_plaintext_and_differs_each_time() {
    let cipher = keyring(KEY_V1);
    let a = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    let b = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    assert_ne!(a.ciphertext, b.ciphertext);
    let raw = STANDARD.decode(&a.ciphertext).unwrap();
    assert!(!raw.windows(15).any(|w| w == b"fake-app-secret"));
}

#[test]
fn fails_with_wrong_aad() {
    let cipher = keyring(KEY_V1);
    let sealed = cipher.seal(b"fake-app-secret", &aad()).unwrap();

    for wrong in [
        Aad::new(&["ws-2", "conn-1", "app_secret"]),
        Aad::new(&["ws-1", "conn-2", "app_secret"]),
        Aad::new(&["ws-1", "conn-1", "system_user_token"]),
        Aad::new(&["ws-1", "conn-1"]),
    ] {
        assert_eq!(cipher.open(&sealed, &wrong), Err(Error::Decrypt));
    }
}

#[test]
fn aad_parts_are_length_prefixed() {
    let cipher = keyring(KEY_V1);
    let sealed = cipher.seal(b"x", &Aad::new(&["a|b", "c"])).unwrap();
    assert_eq!(
        cipher.open(&sealed, &Aad::new(&["a", "b|c"])),
        Err(Error::Decrypt)
    );
}

#[test]
fn fails_when_any_byte_is_tampered() {
    let cipher = keyring(KEY_V1);
    let sealed = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    let raw = STANDARD.decode(&sealed.ciphertext).unwrap();

    for i in 0..raw.len() {
        let mut bad = raw.clone();
        bad[i] ^= 0x01;
        let tampered = Sealed {
            key_version: sealed.key_version,
            ciphertext: STANDARD.encode(&bad),
        };
        assert_eq!(
            cipher.open(&tampered, &aad()),
            Err(Error::Decrypt),
            "byte {i}"
        );
    }
}

#[test]
fn fails_on_truncated_or_non_base64_ciphertext() {
    let cipher = keyring(KEY_V1);
    let sealed = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    let raw = STANDARD.decode(&sealed.ciphertext).unwrap();

    for bad in [
        STANDARD.encode(&raw[..raw.len() - 1]),
        STANDARD.encode(&raw[..10]),
        String::new(),
        "not base64!".to_owned(),
    ] {
        let sealed = Sealed {
            key_version: 1,
            ciphertext: bad,
        };
        assert_eq!(cipher.open(&sealed, &aad()), Err(Error::Decrypt));
    }
}

#[test]
fn fails_with_a_different_master_key() {
    let sealed = keyring(KEY_V1).seal(b"fake-app-secret", &aad()).unwrap();
    assert_eq!(keyring(OTHER_V1).open(&sealed, &aad()), Err(Error::Decrypt));
}

#[test]
fn seals_with_highest_version_and_opens_older_versions() {
    let old = keyring(KEY_V1).seal(b"old-secret", &aad()).unwrap();
    assert_eq!(old.key_version, 1);

    let rotated = keyring(&format!("{KEY_V2},{KEY_V1}"));
    let new = rotated.seal(b"new-secret", &aad()).unwrap();

    assert_eq!(new.key_version, 2);
    assert_eq!(rotated.open(&old, &aad()).unwrap(), b"old-secret");
    assert_eq!(rotated.open(&new, &aad()).unwrap(), b"new-secret");
}

#[test]
fn rejects_unknown_key_version() {
    let sealed = keyring(KEY_V2).seal(b"fake-app-secret", &aad()).unwrap();
    assert_eq!(
        keyring(KEY_V1).open(&sealed, &aad()),
        Err(Error::UnknownKeyVersion(2))
    );
}

#[test]
fn key_version_is_bound_to_the_ciphertext() {
    // Same key bytes under two versions: relabelling the version must fail.
    let cipher = keyring(&format!("{KEY_V1},2:{}", KEY_V1.split_once(':').unwrap().1));
    let mut sealed = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    assert_eq!(sealed.key_version, 2);
    sealed.key_version = 1;
    assert_eq!(cipher.open(&sealed, &aad()), Err(Error::Decrypt));
}

#[test]
fn rejects_malformed_keyrings() {
    let short = STANDARD.encode([1u8; 16]);
    for spec in [
        "",
        " , ",
        "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=",
        "0:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=",
        "x:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=",
        "1:not-base64!",
        &format!("1:{short}"),
        &format!("{KEY_V1},{OTHER_V1}"),
    ] {
        assert!(
            matches!(Keyring::parse(spec), Err(Error::InvalidKeyring(_))),
            "{spec:?}"
        );
    }
}

#[test]
fn keyring_debug_and_errors_never_show_key_material() {
    let cipher = keyring(&format!(" {KEY_V2} , {KEY_V1} "));
    assert_eq!(cipher.current_version(), 2);
    let debug = format!("{cipher:?}");
    assert!(
        !debug.contains("AgIC") && !debug.contains("AQEB"),
        "{debug}"
    );

    let err = Keyring::parse("1:AQEB").unwrap_err().to_string();
    assert!(!err.contains("AQEB"), "{err}");
}

#[test]
fn sealed_round_trips_through_json() {
    let cipher = keyring(KEY_V1);
    let sealed = cipher.seal(b"fake-app-secret", &aad()).unwrap();
    let json = serde_json::to_string(&sealed).unwrap();
    let back: Sealed = serde_json::from_str(&json).unwrap();
    assert_eq!(cipher.open(&back, &aad()).unwrap(), b"fake-app-secret");
}
