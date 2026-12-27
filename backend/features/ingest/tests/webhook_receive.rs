//! Seam 1: Meta webhook POST per Meta App Connection: signature check on
//! the raw body, whole-payload dedupe, raw payload retention (message
//! content stripped: `webhook_privacy.rs`).

mod common;

use axum::body::Body;
use axum::http::Request;
use common::{APP_SECRET, Harness, WORKSPACE_ID};
use hmac::{Hmac, Mac};
use infra_db::Query;
use infra_runtime::testing::{TestResponse, send};
use ingest::data::datasources::db_datasource::{
    MetaAppConnectionRow, WebhookDedupeRow, WebhookPayloadRow, connection_key,
};
use sha2::Sha256;

const IMPENDING: &str =
    include_str!("fixtures/meta_webhooks/template_category_update_impending.json");

const FIXTURES: &[&str] = &[
    include_str!("fixtures/meta_webhooks/messages_status_sent_with_pricing.json"),
    include_str!("fixtures/meta_webhooks/messages_status_delivered_and_read.json"),
    include_str!("fixtures/meta_webhooks/messages_status_failed_frequency_cap.json"),
    include_str!("fixtures/meta_webhooks/template_category_update_impending.json"),
    include_str!("fixtures/meta_webhooks/template_category_update_applied.json"),
    include_str!("fixtures/meta_webhooks/template_category_update_applied_without_previous.json"),
    include_str!("fixtures/meta_webhooks/phone_number_quality_update.json"),
    include_str!("fixtures/meta_webhooks/message_template_quality_update.json"),
];

fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

async fn post(
    h: &Harness,
    connection_id: &str,
    signature: Option<&str>,
    body: &[u8],
) -> TestResponse {
    let mut req = Request::post(format!("/webhooks/meta/{connection_id}"))
        .header("content-type", "application/json");
    if let Some(signature) = signature {
        req = req.header("x-hub-signature-256", signature);
    }
    send(h.app(), req.body(Body::from(body.to_vec())).unwrap()).await
}

async fn stored_payloads(h: &Harness, connection_id: &str) -> Vec<WebhookPayloadRow> {
    h.db.table::<WebhookPayloadRow>()
        .query(Query::partition(connection_id))
        .await
        .unwrap()
        .items
}

async fn dedupe_keys(h: &Harness, connection_id: &str) -> Vec<WebhookDedupeRow> {
    h.db.table::<WebhookDedupeRow>()
        .query(Query::partition(connection_id))
        .await
        .unwrap()
        .items
}

#[tokio::test]
async fn accepts_signed_payload_and_stores_its_metadata() {
    let h = Harness::new().await;
    let signature = sign(APP_SECRET, IMPENDING.as_bytes());

    let res = post(&h, &h.connection_id, Some(&signature), IMPENDING.as_bytes()).await;

    assert_eq!(res.status, 200);
    let stored = stored_payloads(&h, &h.connection_id).await;
    assert_eq!(stored.len(), 1);
    // Nothing in a template event is message content: all of it is kept.
    let stored_body: serde_json::Value = serde_json::from_str(&stored[0].body).unwrap();
    let sent_body: serde_json::Value = serde_json::from_str(IMPENDING).unwrap();
    assert_eq!(stored_body, sent_body);
    assert_eq!(stored[0].workspace_id, WORKSPACE_ID);
}

#[tokio::test]
async fn accepts_known_good_signature_vector() {
    // Computed with: openssl dgst -sha256 -hmac fake-app-secret-for-tests <fixture>
    let h = Harness::new().await;
    let signature = "sha256=659a7702c8b206d058cc2d751dffe0e52d21046b81fc64c97a58ce4ea5e9096b";

    let res = post(&h, &h.connection_id, Some(signature), IMPENDING.as_bytes()).await;

    assert_eq!(res.status, 200);
}

#[tokio::test]
async fn raw_payload_kept_30_days_and_dedupe_key_7_days() {
    let h = Harness::new().await;
    post(
        &h,
        &h.connection_id,
        Some(&sign(APP_SECRET, IMPENDING.as_bytes())),
        IMPENDING.as_bytes(),
    )
    .await;

    let payload = &stored_payloads(&h, &h.connection_id).await[0];
    let dedupe = &dedupe_keys(&h, &h.connection_id).await[0];

    assert_eq!(payload.expires_at - payload.received_at, 30 * 24 * 3600);
    assert_eq!(dedupe.expires_at - dedupe.received_at, 7 * 24 * 3600);
    // `shasum -a 256` of the fixture file.
    let expected = "6534ee78cb39e97563900ee2819f911dbb66fa6e8b96adf6279e42992f1cf59f";
    assert_eq!(dedupe.sha256, expected);
    assert_eq!(payload.sha256, expected);
}

#[tokio::test]
async fn duplicate_payload_returns_200_and_is_stored_once() {
    let h = Harness::new().await;
    let signature = sign(APP_SECRET, IMPENDING.as_bytes());

    let first = post(&h, &h.connection_id, Some(&signature), IMPENDING.as_bytes()).await;
    let second = post(&h, &h.connection_id, Some(&signature), IMPENDING.as_bytes()).await;

    assert_eq!(first.status, 200);
    assert_eq!(second.status, 200);
    assert_eq!(stored_payloads(&h, &h.connection_id).await.len(), 1);
    assert_eq!(dedupe_keys(&h, &h.connection_id).await.len(), 1);
}

#[tokio::test]
async fn every_fixture_is_accepted_and_stored_once() {
    let h = Harness::new().await;

    for body in FIXTURES.iter().chain(FIXTURES) {
        let res = post(
            &h,
            &h.connection_id,
            Some(&sign(APP_SECRET, body.as_bytes())),
            body.as_bytes(),
        )
        .await;
        assert_eq!(res.status, 200);
    }

    assert_eq!(
        stored_payloads(&h, &h.connection_id).await.len(),
        FIXTURES.len()
    );
}

#[tokio::test]
async fn missing_signature_is_401_and_nothing_stored() {
    let h = Harness::new().await;

    let res = post(&h, &h.connection_id, None, IMPENDING.as_bytes()).await;

    assert_eq!(res.status, 401);
    assert!(stored_payloads(&h, &h.connection_id).await.is_empty());
    assert!(dedupe_keys(&h, &h.connection_id).await.is_empty());
}

#[tokio::test]
async fn bad_signatures_are_401_and_nothing_stored() {
    let h = Harness::new().await;
    let good = sign(APP_SECRET, IMPENDING.as_bytes());
    let hex_only = good.trim_start_matches("sha256=").to_owned();
    let mut flipped = good.clone().into_bytes();
    let last = flipped.len() - 1;
    flipped[last] = if flipped[last] == b'0' { b'1' } else { b'0' };
    let flipped = String::from_utf8(flipped).unwrap();

    for signature in [
        sign("wrong-secret", IMPENDING.as_bytes()),
        sign(APP_SECRET, b"other body"),
        flipped,
        hex_only,
        "sha256=".to_owned(),
        "sha256=zz".to_owned(),
        "sha1=abc".to_owned(),
        String::new(),
    ] {
        let res = post(&h, &h.connection_id, Some(&signature), IMPENDING.as_bytes()).await;
        assert_eq!(res.status, 401, "{signature:?}");
    }
    assert!(stored_payloads(&h, &h.connection_id).await.is_empty());
}

#[tokio::test]
async fn body_altered_after_signing_is_401() {
    let h = Harness::new().await;
    let signature = sign(APP_SECRET, IMPENDING.as_bytes());
    let altered = IMPENDING.replace("MARKETING", "UTILITY");

    let res = post(&h, &h.connection_id, Some(&signature), altered.as_bytes()).await;

    assert_eq!(res.status, 401);
    assert!(stored_payloads(&h, &h.connection_id).await.is_empty());
}

#[tokio::test]
async fn signature_uses_this_connections_app_secret() {
    let h = Harness::new().await;
    let (other_id, _) = h.add_connection("fake-other-secret").await;
    let body = IMPENDING.as_bytes();

    let wrong = post(&h, &other_id, Some(&sign(APP_SECRET, body)), body).await;
    let right = post(&h, &other_id, Some(&sign("fake-other-secret", body)), body).await;

    assert_eq!(wrong.status, 401);
    assert_eq!(right.status, 200);
    assert_eq!(stored_payloads(&h, &other_id).await.len(), 1);
    assert!(stored_payloads(&h, &h.connection_id).await.is_empty());
}

#[tokio::test]
async fn same_body_on_two_connections_is_stored_for_each() {
    let h = Harness::new().await;
    let (other_id, _) = h.add_connection(APP_SECRET).await;
    let signature = sign(APP_SECRET, IMPENDING.as_bytes());

    post(&h, &h.connection_id, Some(&signature), IMPENDING.as_bytes()).await;
    post(&h, &other_id, Some(&signature), IMPENDING.as_bytes()).await;

    assert_eq!(stored_payloads(&h, &h.connection_id).await.len(), 1);
    assert_eq!(stored_payloads(&h, &other_id).await.len(), 1);
}

#[tokio::test]
async fn unknown_connection_is_404() {
    let h = Harness::new().await;
    let signature = sign(APP_SECRET, IMPENDING.as_bytes());

    let res = post(
        &h,
        "no-such-connection",
        Some(&signature),
        IMPENDING.as_bytes(),
    )
    .await;

    assert_eq!(res.status, 404);
}

#[tokio::test]
async fn non_utf8_body_with_valid_signature_is_400_and_not_stored() {
    let h = Harness::new().await;
    let body = [0xff, 0xfe, 0x00];

    let res = post(&h, &h.connection_id, Some(&sign(APP_SECRET, &body)), &body).await;

    assert_eq!(res.status, 400);
    assert!(stored_payloads(&h, &h.connection_id).await.is_empty());
}

#[tokio::test]
async fn connection_secrets_are_stored_encrypted_and_token_hashed() {
    let h = Harness::new().await;
    let (other_id, other_token) = h.add_connection("fake-other-secret").await;

    let row =
        h.db.table::<MetaAppConnectionRow>()
            .get(&connection_key(&other_id))
            .await
            .unwrap()
            .unwrap();
    let json = serde_json::to_string(&row).unwrap();

    assert_eq!(row.workspace_id, "ws-other");
    assert!(row.system_user_token.is_some());
    assert!(!json.contains("fake-other-secret"));
    assert!(!json.contains("fake-system-user-token"));
    assert!(!json.contains(&other_token));
}
