//! Clerk verifier against a fake Frontend API (wiremock serves the JWKS).
//! Fixture keys in `tests/fixtures/` are throwaway test keys.
#![cfg(feature = "clerk")]

use std::time::{SystemTime, UNIX_EPOCH};

use infra_auth::clerk::{ClerkConfig, ClerkVerifier};
use infra_auth::{AuthError, TokenVerifier};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SIGNING_KEY: &str = include_str!("fixtures/test_signing_key.pem");
const OTHER_KEY: &str = include_str!("fixtures/other_signing_key.pem");
const JWKS: &str = include_str!("fixtures/jwks.json");
const APP_ORIGIN: &str = "https://app.example.test";

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

struct Fixture {
    server: MockServer,
    verifier: ClerkVerifier,
}

async fn fixture() -> Fixture {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/jwks.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JWKS, "application/json"))
        .mount(&server)
        .await;
    let verifier = ClerkVerifier::new(ClerkConfig::new(&server.uri(), vec![APP_ORIGIN.to_owned()]));
    Fixture { server, verifier }
}

fn claims(issuer: &str) -> Value {
    json!({
        "sub": "user_2abc",
        "iss": issuer,
        "azp": APP_ORIGIN,
        "sid": "sess_1",
        "iat": now(),
        "nbf": now() - 5,
        "exp": now() + 60,
        "email": "Ann@Example.com",
        "email_verified": true,
        "role": "admin",
    })
}

fn sign_with(claims: &Value, pem: &str, kid: &str, alg: Algorithm) -> String {
    let mut header = Header::new(alg);
    header.kid = Some(kid.to_owned());
    encode(
        &header,
        claims,
        &EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap(),
    )
    .unwrap()
}

fn sign(claims: &Value) -> String {
    sign_with(claims, SIGNING_KEY, "test-kid-1", Algorithm::RS256)
}

#[tokio::test]
async fn accepts_valid_session_token_and_reads_user_claims() {
    let f = fixture().await;
    let user = f
        .verifier
        .verify(&sign(&claims(&f.server.uri())))
        .await
        .unwrap();

    assert_eq!(user.id.as_str(), "user_2abc");
    assert_eq!(user.email, "ann@example.com");
    assert!(user.email_verified);
    assert!(user.is_admin());
}

#[tokio::test]
async fn caches_jwks_across_requests() {
    let f = fixture().await;
    let token = sign(&claims(&f.server.uri()));
    for _ in 0..3 {
        f.verifier.verify(&token).await.unwrap();
    }
    assert_eq!(f.server.received_requests().await.unwrap().len(), 1);
}

async fn rejected(f: &Fixture, token: &str) -> AuthError {
    f.verifier.verify(token).await.unwrap_err()
}

#[tokio::test]
async fn rejects_expired_token() {
    let f = fixture().await;
    let mut c = claims(&f.server.uri());
    c["exp"] = json!(now() - 30);
    assert!(matches!(
        rejected(&f, &sign(&c)).await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn rejects_token_not_yet_valid() {
    let f = fixture().await;
    let mut c = claims(&f.server.uri());
    c["nbf"] = json!(now() + 120);
    assert!(matches!(
        rejected(&f, &sign(&c)).await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn rejects_other_issuer() {
    let f = fixture().await;
    let c = claims("https://evil.clerk.accounts.dev");
    assert!(matches!(
        rejected(&f, &sign(&c)).await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn rejects_unauthorized_party() {
    let f = fixture().await;
    let mut c = claims(&f.server.uri());
    c["azp"] = json!("https://evil.example");
    assert!(matches!(
        rejected(&f, &sign(&c)).await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn accepts_token_without_azp() {
    let f = fixture().await;
    let mut c = claims(&f.server.uri());
    c.as_object_mut().unwrap().remove("azp");
    assert!(f.verifier.verify(&sign(&c)).await.is_ok());
}

#[tokio::test]
async fn rejects_pending_session() {
    let f = fixture().await;
    let mut c = claims(&f.server.uri());
    c["sts"] = json!("pending");
    assert!(matches!(
        rejected(&f, &sign(&c)).await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn rejects_signature_from_another_key() {
    let f = fixture().await;
    let token = sign_with(
        &claims(&f.server.uri()),
        OTHER_KEY,
        "test-kid-1",
        Algorithm::RS256,
    );
    assert!(matches!(rejected(&f, &token).await, AuthError::Invalid(_)));
}

#[tokio::test]
async fn rejects_unknown_kid() {
    let f = fixture().await;
    let token = sign_with(
        &claims(&f.server.uri()),
        SIGNING_KEY,
        "rotated-kid",
        Algorithm::RS256,
    );
    assert!(matches!(rejected(&f, &token).await, AuthError::Invalid(_)));
}

#[tokio::test]
async fn rejects_other_algorithm() {
    let f = fixture().await;
    let token = sign_with(
        &claims(&f.server.uri()),
        SIGNING_KEY,
        "test-kid-1",
        Algorithm::RS512,
    );
    assert!(matches!(rejected(&f, &token).await, AuthError::Invalid(_)));
}

#[tokio::test]
async fn rejects_token_without_email_claim() {
    let f = fixture().await;
    let mut c = claims(&f.server.uri());
    c.as_object_mut().unwrap().remove("email");
    assert!(matches!(
        rejected(&f, &sign(&c)).await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn rejects_garbage() {
    let f = fixture().await;
    assert!(matches!(
        rejected(&f, "not-a-jwt").await,
        AuthError::Invalid(_)
    ));
}

#[tokio::test]
async fn unreachable_jwks_is_unavailable_not_invalid() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let verifier = ClerkVerifier::new(ClerkConfig::new(&server.uri(), vec![APP_ORIGIN.to_owned()]));
    let err = verifier
        .verify(&sign(&claims(&server.uri())))
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::Unavailable(_)));
}
