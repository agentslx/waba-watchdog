//! Own access tokens: signed by `AccessTokenSigner` (the `auth` feature),
//! verified by `JwtVerifier` (every feature). Keys are test fixtures.
#![cfg(feature = "jwt")]

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use infra_auth::jwt::{AccessTokenSigner, JwtConfig, JwtVerifier, SigningKey, VerificationKeys};
use infra_auth::{AuthError, TokenVerifier, User, UserId};
use infra_clock::FakeClock;

// Fake Ed25519 keys (PKCS#8 DER / raw public key, base64). Test only.
const KEY_A: &str = "a:MC4CAQAwBQYDK2VwBCIEIAKYrS8PZcUm0+9qTkENj4sjWOGlbN7GpS2QJKVN7K6C";
const PUB_A: &str = "a:ThmABKUueHfBfBT5luHMUQ1JdnzI9Qf4DzZtAi8xsg4=";
const KEY_B: &str = "b:MC4CAQAwBQYDK2VwBCIEIBfl+7XdKW4oyHPHkU9S7F121Ug//HwgyQNlBH3T4FlD";
const PUB_B: &str = "b:487qc2fYogGepLnq6clGsKy+hieK5lW0Ke63Hgaf8zA=";
/// Key b's private key, labelled with key a's id (a forgery attempt).
const KEY_B_AS_A: &str = "a:MC4CAQAwBQYDK2VwBCIEIBfl+7XdKW4oyHPHkU9S7F121Ug//HwgyQNlBH3T4FlD";

const T0: i64 = 1_900_000_000;
const ISSUER: &str = "https://api.example.test";
const AUDIENCE: &str = "saas-template";
const USER_ID: &str = "0b8f4f5e-7c1a-4c1e-9d55-3f2a1b0c9d8e";

fn user(roles: Vec<String>) -> User {
    User::new(UserId::new(USER_ID), "Ann@Acme.example", true, roles)
}

fn signer(key: &str, issuer: &str, audience: &str) -> AccessTokenSigner {
    AccessTokenSigner::new(SigningKey::parse(key).unwrap(), issuer, audience, 900)
}

fn token(key: &str) -> String {
    signer(key, ISSUER, AUDIENCE)
        .sign(&user(vec![]), T0)
        .unwrap()
}

fn verifier(keys: &str, clock: &FakeClock) -> JwtVerifier {
    JwtVerifier::new(
        JwtConfig {
            issuer: ISSUER.to_owned(),
            audience: AUDIENCE.to_owned(),
            keys: VerificationKeys::parse(keys).unwrap(),
        },
        Arc::new(clock.clone()),
    )
}

fn invalid(r: Result<User, AuthError>) -> bool {
    matches!(r, Err(AuthError::Invalid(_)))
}

#[tokio::test]
async fn signed_token_verifies_with_the_same_claims() {
    let clock = FakeClock::at(T0);
    let token = signer(KEY_A, ISSUER, AUDIENCE)
        .sign(&user(vec!["admin".into()]), T0)
        .unwrap();
    let got = verifier(PUB_A, &clock).verify(&token).await.unwrap();
    assert_eq!(got.id.as_str(), USER_ID);
    assert_eq!(got.email, "ann@acme.example");
    assert!(got.email_verified);
    assert!(got.is_admin());
}

#[tokio::test]
async fn user_without_roles_is_not_admin() {
    let clock = FakeClock::at(T0);
    let got = verifier(PUB_A, &clock).verify(&token(KEY_A)).await.unwrap();
    assert!(!got.is_admin());
}

#[tokio::test]
async fn expired_token_is_rejected() {
    let clock = FakeClock::at(T0);
    let token = token(KEY_A);
    let v = verifier(PUB_A, &clock);
    clock.advance(899);
    assert!(v.verify(&token).await.is_ok());
    clock.advance(10);
    assert!(invalid(v.verify(&token).await));
}

#[tokio::test]
async fn token_issued_in_the_future_is_rejected() {
    let clock = FakeClock::at(T0);
    let token = signer(KEY_A, ISSUER, AUDIENCE)
        .sign(&user(vec![]), T0 + 120)
        .unwrap();
    assert!(invalid(verifier(PUB_A, &clock).verify(&token).await));
}

#[tokio::test]
async fn wrong_audience_or_issuer_is_rejected() {
    let clock = FakeClock::at(T0);
    let v = verifier(PUB_A, &clock);
    let other_aud = signer(KEY_A, ISSUER, "other-app")
        .sign(&user(vec![]), T0)
        .unwrap();
    assert!(invalid(v.verify(&other_aud).await));
    let other_iss = signer(KEY_A, "https://evil.test", AUDIENCE)
        .sign(&user(vec![]), T0)
        .unwrap();
    assert!(invalid(v.verify(&other_iss).await));
}

#[tokio::test]
async fn bad_signature_is_rejected() {
    let clock = FakeClock::at(T0);
    let v = verifier(PUB_A, &clock);
    assert!(invalid(v.verify(&token(KEY_B_AS_A)).await));

    // Tampered payload (role added) keeps the old signature.
    let token = token(KEY_A);
    let parts: Vec<&str> = token.split('.').collect();
    let mut claims: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    claims["role"] = serde_json::json!(["admin"]);
    let tampered = format!(
        "{}.{}.{}",
        parts[0],
        URL_SAFE_NO_PAD.encode(claims.to_string()),
        parts[2]
    );
    assert!(invalid(v.verify(&tampered).await));
}

#[tokio::test]
async fn unsigned_and_garbage_tokens_are_rejected() {
    let clock = FakeClock::at(T0);
    let v = verifier(PUB_A, &clock);
    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none","typ":"JWT","kid":"a"}"#);
    let claims = URL_SAFE_NO_PAD.encode(
        serde_json::json!({"iss": ISSUER, "aud": AUDIENCE, "sub": USER_ID, "email": "x@y.example",
            "email_verified": true, "iat": T0, "exp": T0 + 900})
        .to_string(),
    );
    assert!(invalid(v.verify(&format!("{header}.{claims}.")).await));
    assert!(invalid(v.verify("not-a-jwt").await));
}

#[tokio::test]
async fn rotation_old_and_new_keys_verify_retired_key_does_not() {
    let clock = FakeClock::at(T0);
    let both = verifier(&format!("{PUB_B},{PUB_A}"), &clock);
    assert!(both.verify(&token(KEY_A)).await.is_ok());
    assert!(both.verify(&token(KEY_B)).await.is_ok());
    // Key a retired: its tokens stop working.
    assert!(invalid(verifier(PUB_B, &clock).verify(&token(KEY_A)).await));
}

#[test]
fn key_parsing_rejects_bad_input() {
    for bad in ["", "nokid", "a:not-base64!", "a:AAAA", ":AAAA"] {
        assert!(SigningKey::parse(bad).is_err(), "{bad}");
    }
    for bad in ["", "a:AAAA", "nokid", &format!("{PUB_A},{PUB_A}")] {
        assert!(VerificationKeys::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn signing_key_debug_hides_the_key() {
    let key = SigningKey::parse(KEY_A).unwrap();
    assert!(!format!("{key:?}").contains("MC4C"));
}

#[tokio::test]
async fn second_factor_and_session_claims_round_trip() {
    let clock = FakeClock::at(T0);
    let mfa = user(vec!["admin".into()])
        .with_amr(&["email", "otp"])
        .with_mfa_enrolled(true)
        .with_session("fam-1");
    let signed = signer(KEY_A, ISSUER, AUDIENCE).sign(&mfa, T0).unwrap();
    let got = verifier(PUB_A, &clock).verify(&signed).await.unwrap();
    assert_eq!(got.amr, vec!["email".to_owned(), "otp".to_owned()]);
    assert!(got.has_mfa());
    assert!(got.mfa_enrolled);
    assert_eq!(got.session_id.as_deref(), Some("fam-1"));

    // Without the claims: no second factor, no session id.
    let got = verifier(PUB_A, &clock).verify(&token(KEY_A)).await.unwrap();
    assert!(got.amr.is_empty() && !got.has_mfa() && !got.mfa_enrolled);
    assert_eq!(got.session_id, None);
}

#[tokio::test]
async fn amr_cannot_be_added_without_the_signature() {
    let clock = FakeClock::at(T0);
    let token = token(KEY_A);
    let parts: Vec<&str> = token.split('.').collect();
    let mut claims: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    claims["amr"] = serde_json::json!(["email", "otp"]);
    let tampered = format!(
        "{}.{}.{}",
        parts[0],
        URL_SAFE_NO_PAD.encode(claims.to_string()),
        parts[2]
    );
    assert!(invalid(verifier(PUB_A, &clock).verify(&tampered).await));
}
