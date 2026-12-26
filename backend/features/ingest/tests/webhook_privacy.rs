//! Seam 1: message content (inbound bodies, media, captions, locations,
//! shared contacts, interactive replies, profile names) never reaches
//! stored state or the event bus. Every content value in the fixtures
//! carries a `SECRET` marker.

mod common;

use axum::body::Body;
use axum::http::Request;
use common::{APP_SECRET, Harness};
use hmac::{Hmac, Mac};
use infra_db::Query;
use infra_runtime::testing::{TestResponse, send};
use ingest::data::datasources::db_datasource::{
    ObservationDedupeRow, WebhookDedupeRow, WebhookPayloadRow,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use shared_entities::observation::{MessageStatus, event_types};

const INBOUND: &[(&str, &str)] = &[
    (
        "text",
        include_str!("fixtures/meta_webhooks/messages_inbound_text.json"),
    ),
    (
        "image",
        include_str!("fixtures/meta_webhooks/messages_inbound_image.json"),
    ),
    (
        "location",
        include_str!("fixtures/meta_webhooks/messages_inbound_location.json"),
    ),
    (
        "contacts",
        include_str!("fixtures/meta_webhooks/messages_inbound_contacts.json"),
    ),
    (
        "interactive",
        include_str!("fixtures/meta_webhooks/messages_inbound_interactive_reply.json"),
    ),
];

/// Content values in the fixtures that carry no `SECRET` marker.
const UNMARKED_CONTENT: &[&str] = &[
    "48.8583701",
    "2.2944813",
    "4111",
    "lookaside",
    "secret@example.com",
    "image/jpeg",
    "wamid.REPLIED_TO",
    "wamid.REACTED_TO",
    "button_reply",
];

fn sign(body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(APP_SECRET.as_bytes()).unwrap();
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

async fn post(h: &Harness, body: &str) -> TestResponse {
    let req = Request::post(format!("/webhooks/meta/{}", h.connection_id))
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign(body.as_bytes()))
        .body(Body::from(body.to_owned()))
        .unwrap();
    send(h.app(), req).await
}

async fn stored_payloads(h: &Harness) -> Vec<WebhookPayloadRow> {
    h.db.table::<WebhookPayloadRow>()
        .query(Query::partition(&h.connection_id))
        .await
        .unwrap()
        .items
}

/// Everything a webhook left behind: stored rows and published envelopes.
async fn everything_kept(h: &Harness) -> String {
    let payloads = stored_payloads(h).await;
    let dedupe =
        h.db.table::<WebhookDedupeRow>()
            .query(Query::partition(&h.connection_id))
            .await
            .unwrap()
            .items;
    let observations =
        h.db.table::<ObservationDedupeRow>()
            .query(Query::partition(common::WORKSPACE_ID))
            .await
            .unwrap()
            .items;
    let published: Vec<String> = h
        .bus
        .published()
        .iter()
        .map(|e| serde_json::to_string(e).unwrap())
        .collect();
    format!(
        "{}\n{}\n{}\n{}",
        serde_json::to_string(&payloads).unwrap(),
        serde_json::to_string(&dedupe).unwrap(),
        serde_json::to_string(&observations).unwrap(),
        published.join("\n"),
    )
}

#[tokio::test]
async fn inbound_message_content_is_never_stored_or_published() {
    for (kind, body) in INBOUND {
        let h = Harness::new().await;

        let res = post(&h, body).await;

        assert_eq!(res.status, 200, "{kind}");
        assert_eq!(stored_payloads(&h).await.len(), 1, "{kind}");
        let kept = everything_kept(&h).await;
        assert!(!kept.contains("SECRET"), "{kind}: {kept}");
        for content in UNMARKED_CONTENT {
            assert!(!kept.contains(content), "{kind}: {content} in {kept}");
        }
    }
}

#[tokio::test]
async fn stored_inbound_message_keeps_only_its_metadata() {
    let h = Harness::new().await;

    post(&h, INBOUND[0].1).await;

    let stored: Value = serde_json::from_str(&stored_payloads(&h).await[0].body).unwrap();
    assert_eq!(
        stored,
        json!({ "object": "whatsapp_business_account", "entry": [{ "id": "102290129340398",
            "changes": [{ "field": "messages", "value": {
                "messaging_product": "whatsapp",
                "metadata": { "display_phone_number": "15550783881",
                              "phone_number_id": "106540352242922" },
                "contacts": [{ "wa_id": "16505551234" }],
                "messages": [{ "from": "16505551234", "id": "wamid.INBOUND_TEXT_0001",
                               "timestamp": "1782460900", "type": "text" }] } }] }] })
    );
}

#[tokio::test]
async fn status_next_to_inbound_messages_is_still_published() {
    let h = Harness::new().await;

    post(&h, INBOUND[4].1).await;

    let events = h.bus.published_of(event_types::MESSAGE_STATUS);
    assert_eq!(events.len(), 1);
    let status: MessageStatus = events[0].decode().unwrap();
    assert_eq!(status.wamid, "wamid.INTERACTIVE_STATUS_0001");
    assert_eq!(
        status.pricing.and_then(|p| p.category).as_deref(),
        Some("utility")
    );
}

#[tokio::test]
async fn dedupe_key_is_the_hash_of_the_original_body_so_retries_dedupe() {
    let h = Harness::new().await;
    let body = INBOUND[1].1;

    post(&h, body).await;
    let retry = post(&h, body).await;

    assert_eq!(retry.status, 200);
    let payloads = stored_payloads(&h).await;
    assert_eq!(payloads.len(), 1);
    assert_eq!(payloads[0].sha256, hex::encode(Sha256::digest(body)));
}
