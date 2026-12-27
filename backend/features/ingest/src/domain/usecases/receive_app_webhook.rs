//! Webhooks of the product's own Meta app (Tech Provider Data Mode). One
//! URL for every WABA connected through Embedded Signup, signed with the
//! product's App Secret. After the signature check the body is split by
//! WABA (`entry[].id`), each WABA is routed to the Tech Provider connection
//! holding its claim, and each connection's part goes through the same path
//! as any other webhook (sanitize, dedupe, publish Observations, mark). A
//! WABA nobody connected is dropped. A part that fails makes the whole
//! delivery fail so Meta retries; parts already stored are then deduped.

use std::collections::HashMap;

use serde_json::Value;

use crate::domain::entities::connection::DataMode;
use crate::domain::entities::connection_health::{HealthIssue, HealthScope, IssueCode, Signal};
use crate::domain::entities::raw_payload::StoreOutcome;
use crate::domain::entities::tech_provider::{ProductApp, part_sha256, payload_of, split_by_waba};
use crate::domain::usecases::manage_connections::note;
use crate::domain::usecases::receive_webhook::{
    Ports, ReceiveError, Target, signature_is_valid, store,
};

pub struct ReceivedAppWebhook {
    /// Value of the `X-Hub-Signature-256` header, if any.
    pub signature: Option<String>,
    /// Raw request body, exactly as received.
    pub body: Vec<u8>,
    /// Unix seconds.
    pub received_at: i64,
}

/// What happened to a delivery (for logs).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AppWebhookOutcome {
    pub stored: usize,
    pub duplicates: usize,
    /// Entries of WABAs no Tech Provider connection holds.
    pub unrouted: usize,
}

pub async fn receive_app_webhook(
    webhook: ReceivedAppWebhook,
    app: &ProductApp,
    ports: Ports<'_>,
) -> Result<AppWebhookOutcome, ReceiveError> {
    let signature = webhook.signature.as_deref().unwrap_or_default();
    if !signature_is_valid(&app.app_secret, &webhook.body, signature) {
        return Err(ReceiveError::BadSignature);
    }
    let body = std::str::from_utf8(&webhook.body).map_err(|_| ReceiveError::NotUtf8)?;
    let at = webhook.received_at;

    // Group entries per connection, in order of first appearance.
    let mut outcome = AppWebhookOutcome::default();
    let mut routes: HashMap<String, Option<Target>> = HashMap::new();
    let mut groups: Vec<(Target, Vec<Value>)> = Vec::new();
    for (waba_id, entry) in split_by_waba(body) {
        if !routes.contains_key(&waba_id) {
            let route = ports
                .connections
                .tech_provider_route(&waba_id)
                .await?
                .map(|r| Target {
                    connection_id: r.connection_id,
                    workspace_id: r.workspace_id,
                    source: DataMode::TechProvider,
                });
            routes.insert(waba_id.clone(), route);
        }
        let Some(Some(target)) = routes.get(&waba_id) else {
            outcome.unrouted += 1;
            continue;
        };
        match groups
            .iter_mut()
            .find(|(t, _)| t.connection_id == target.connection_id)
        {
            Some((_, entries)) => entries.push(entry),
            None => groups.push((
                Target {
                    connection_id: target.connection_id.clone(),
                    workspace_id: target.workspace_id.clone(),
                    source: target.source,
                },
                vec![entry],
            )),
        }
    }

    let mut failure: Option<ReceiveError> = None;
    for (target, entries) in groups {
        let part = payload_of(&entries);
        match store(&target, part_sha256(&part), &part, at, &ports).await {
            Ok((stored, waba_ids)) => {
                match stored {
                    StoreOutcome::Stored => outcome.stored += 1,
                    StoreOutcome::Duplicate => outcome.duplicates += 1,
                }
                for waba_id in waba_ids {
                    let scope = HealthScope::Waba(waba_id);
                    note(
                        ports.health,
                        &target.connection_id,
                        scope,
                        Signal::Event { at },
                    )
                    .await;
                }
            }
            Err(e) => {
                let issue = Signal::Issue(HealthIssue {
                    code: IssueCode::WebhookProcessingFailed,
                    at,
                });
                note(
                    ports.health,
                    &target.connection_id,
                    HealthScope::Connection,
                    issue,
                )
                .await;
                failure.get_or_insert(e);
            }
        }
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(outcome),
    }
}
