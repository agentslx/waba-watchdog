//! Seam 1: message content (inbound bodies, media, captions, locations,
//! shared contacts, interactive replies, profile names) and end-user phone
//! numbers never reach stored state or the event bus. Every content value
//! in the fixtures carries a `SECRET` marker; phone numbers are listed in
//! [`END_USER_NUMBERS`].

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

const STATUSES: &[(&str, &str)] = &[
    (
        "sent",
        include_str!("fixtures/meta_webhooks/messages_status_sent_with_pricing.json"),
    ),
    (
        "delivered_and_read",
        include_str!("fixtures/meta_webhooks/messages_status_delivered_and_read.json"),
    ),
    (
        "frequency_cap",
        include_str!("fixtures/meta_webhooks/messages_status_failed_frequency_cap.json"),
    ),
    (
        "free_tier",
        include_str!(
            "fixtures/meta_webhooks/messages_status_read_without_delivered_free_tier.json"
        ),
    ),
];

/// Recipient and sender numbers in the fixtures (full and as the local
/// part, so no formatted copy slips through).
const END_USER_NUMBERS: &[&str] = &[
    "16505551234",
    "6505551234",
    "5511987654321",
    "11987654321",
    "628123456789",
    "8123456789",
    "6281987654321",
    "81987654321",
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
    sign_with(APP_SECRET, body)
}

fn sign_with(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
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
        assert!(!kept.contains("wamid."), "{kind}: wamid in {kept}");
        for content in UNMARKED_CONTENT.iter().chain(END_USER_NUMBERS) {
            assert!(!kept.contains(content), "{kind}: {content} in {kept}");
        }
    }
}

#[tokio::test]
async fn recipient_numbers_are_never_stored_or_published() {
    for (kind, body) in STATUSES {
        let h = Harness::new().await;

        let res = post(&h, body).await;

        assert_eq!(res.status, 200, "{kind}");
        assert!(!h.bus.published().is_empty(), "{kind}");
        let kept = everything_kept(&h).await;
        assert!(!kept.contains("recipient_id"), "{kind}: {kept}");
        // Meta message ids often embed the number in base64: only a pseudonym.
        assert!(!kept.contains("wamid."), "{kind}: wamid in {kept}");
        for number in END_USER_NUMBERS {
            assert!(!kept.contains(number), "{kind}: {number} in {kept}");
        }
    }
}

#[tokio::test]
async fn published_status_carries_recipient_country_and_hash() {
    let h = Harness::new().await;

    post(&h, STATUSES[1].1).await;

    let statuses: Vec<MessageStatus> = h
        .bus
        .published_of(event_types::MESSAGE_STATUS)
        .iter()
        .map(|e| e.decode().unwrap())
        .collect();
    let countries: Vec<Option<&str>> = statuses
        .iter()
        .map(|s| s.recipient_country.as_deref())
        .collect();
    assert_eq!(countries, [Some("US"), Some("BR")]);
    let us = statuses[0].recipient_hash.as_deref().unwrap();
    assert!(us.starts_with("1:"), "{us}");
    assert_ne!(statuses[0].recipient_hash, statuses[1].recipient_hash);
}

#[tokio::test]
async fn same_recipient_has_one_hash_per_workspace() {
    let h = Harness::new().await;
    let (other, _) = h.add_connection("fake-app-secret-other").await;
    let sent = STATUSES[0].1;
    let interactive = INBOUND[4].1;

    post(&h, sent).await;
    post(&h, interactive).await;
    let req = Request::post(format!("/webhooks/meta/{other}"))
        .header(
            "x-hub-signature-256",
            sign_with("fake-app-secret-other", sent.as_bytes()),
        )
        .body(Body::from(sent.to_owned()))
        .unwrap();
    assert_eq!(send(h.app(), req).await.status, 200);

    let by_workspace: Vec<(String, String)> = h
        .bus
        .published_of(event_types::MESSAGE_STATUS)
        .iter()
        .map(|e| {
            let s: MessageStatus = e.decode().unwrap();
            (e.workspace_id.clone().unwrap(), s.recipient_hash.unwrap())
        })
        .collect();
    assert_eq!(by_workspace.len(), 3, "{by_workspace:?}");
    let (ws, first) = &by_workspace[0];
    let (_, same_person) = &by_workspace[1];
    let (other_ws, other_workspace) = &by_workspace[2];
    assert_eq!(first, same_person, "same recipient, same Workspace");
    assert_ne!(ws, other_ws);
    assert_ne!(first, other_workspace, "same recipient, other Workspace");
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
                "messages": [{ "id": common::wamid("wamid.INBOUND_TEXT_0001"),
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
    assert_eq!(status.wamid, common::wamid("wamid.INTERACTIVE_STATUS_0001"));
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
