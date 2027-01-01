//! Seam 2: Action Webhook payload (versioned schema, advisory, suggested
//! action + scope) and signature (HMAC-SHA256 over `<timestamp>.<body>`,
//! replay window), plus the Channel's signing secret (generated, shown once,
//! rotated).

mod common;

use std::sync::{Arc, Mutex};

use alerts::data::channels_impl::{DbChannels, NotifierWebhookUrls};
use alerts::data::renderer::CatalogRenderer;
use alerts::domain::entities::action_webhook::{
    ActionKind, EVENT_HEADER, ID_HEADER, REPLAY_WINDOW_SECS, SCHEMA_VERSION, SIGNATURE_HEADER,
    TIMESTAMP_HEADER, VerifyError, headers, payload, sign, suggest, verify,
};
use alerts::domain::entities::alert::{Alert, AlertState};
use alerts::domain::entities::channel::{Address, ChannelKind};
use alerts::domain::entities::message::{AppLink, OutgoingMessage};
use alerts::domain::entities::playbook::playbook_for;
use alerts::domain::repositories::{
    AlertRenderer, ChannelRepository, ChannelTexts, SecretGenerator, StoreError, TelegramLinks,
};
use alerts::domain::usecases::manage_channels::{
    ChannelDeps, ChannelError, ChannelPatch, TargetInput, create_channel, rotate_signing_secret,
    update_channel,
};
use async_trait::async_trait;
use common::*;
use infra_cipher::Keyring;
use infra_db::Db;
use infra_i18n::Catalog;
use serde_json::{Value, json};
use shared_entities::budget::{BudgetScope, BudgetThresholdLevel, BudgetThresholdReached};
use shared_entities::cost_impact::{CostImpact, CostImpactUnknown, VolumeSource};
use shared_entities::phone_quality::{PhoneQualityChanged, QualityChangeKind, QualityRating};
use shared_entities::reclassification::ReclassificationKind;

const SECRET: &str = "whsec_test_0123456789abcdef";
const BASE: &str = "https://app.watchdog.example";

fn link(l: &AppLink) -> String {
    match l {
        AppLink::Alert { alert_id } => format!("{BASE}/en/alerts/view/?id={alert_id}"),
        AppLink::Page(p) => format!("{BASE}/en{}", p.path()),
        AppLink::Channels => format!("{BASE}/en/alerts/channels/"),
    }
}

fn message_for(alert: &Alert) -> OutgoingMessage {
    let renderer = CatalogRenderer::new(Catalog::embedded().unwrap());
    let playbook = playbook_for(alert);
    let rendered = renderer.render(alert, &playbook, "en", "UTC");
    OutgoingMessage::compose(alert, &rendered)
}

fn alert_of(kind: ReclassificationKind, to: &str) -> Alert {
    Alert::from_reclassification("a1".into(), "sig", &signal(kind, to, 2), T0)
}

fn json_of(m: &OutgoingMessage, now: i64) -> Value {
    serde_json::to_value(payload(m, &link, now)).unwrap()
}

#[test]
fn applied_marketing_suggests_pausing_the_template_and_says_it_is_advisory() {
    let alert = alert_of(ReclassificationKind::Applied, "MARKETING");
    let p = json_of(&message_for(&alert), T0 + 5);

    assert_eq!(p["schema_version"], SCHEMA_VERSION);
    assert_eq!(p["schema_version"], 1);
    assert_eq!(p["event"], "alert.opened");
    assert_eq!(p["id"], "a1");
    assert_eq!(p["sent_at"], "2027-01-15T10:00:05Z");
    assert_eq!(p["advisory"], true);
    assert!(
        p["notice"].as_str().unwrap().contains("never acts"),
        "{}",
        p["notice"]
    );
    assert_eq!(p["workspace_id"], WS);
    assert_eq!(
        p["suggested_action"],
        json!({"action": "pause", "target": "template", "reason": "reclassified_to_marketing"})
    );
    assert_eq!(
        p["scope"],
        json!({
            "waba_id": "1001", "template_id": "3001",
            "template_name": "order_update", "template_language": "en_US",
            "phone_number_id": null, "display_phone_number": null
        })
    );
    let a = &p["alert"];
    assert_eq!(a["id"], "a1");
    assert_eq!(a["type"], "reclassification_applied");
    assert_eq!(a["severity"], "critical");
    assert_eq!(a["state"], "open");
    assert_eq!(a["created_at"], "2027-01-15T10:00:00Z");
    assert_eq!(a["url"], format!("{BASE}/en/alerts/view/?id=a1"));
    assert!(!a["title"].as_str().unwrap().is_empty());
    assert!(!a["summary"].as_str().unwrap().is_empty());
    assert_eq!(
        p["facts"],
        json!({
            "from_category": "UTILITY", "to_category": "MARKETING",
            "applies_at": null, "detected_at": "2027-01-15T10:00:00Z",
            "appeal_until": "2027-03-16T10:00:00Z"
        })
    );
    let pb = &p["playbook"];
    assert_eq!(p["locale"], "en");
    assert!(!pb["what"].as_str().unwrap().is_empty());
    assert!(!pb["why"].as_str().unwrap().is_empty());
    let steps = pb["steps"].as_array().unwrap();
    assert!(steps.len() >= 3);
    assert!(steps.iter().any(|s| s["url"].is_string()));
    assert!(steps.iter().all(|s| s["text"].is_string()));
}

#[test]
fn suggested_action_follows_the_alert() {
    use ReclassificationKind::*;
    let cases = [
        (
            Applied,
            "MARKETING",
            ActionKind::Pause,
            "reclassified_to_marketing",
        ),
        (
            Impending,
            "MARKETING",
            ActionKind::Review,
            "reclassification_to_marketing_announced",
        ),
        (Applied, "UTILITY", ActionKind::None, "reclassified"),
        (
            Impending,
            "AUTHENTICATION",
            ActionKind::None,
            "reclassification_announced",
        ),
    ];
    for (kind, to, action, reason) in cases {
        let s = suggest(&alert_of(kind, to));
        assert_eq!((s.action, s.reason), (action, reason), "{kind:?} {to}");
        assert_eq!(s.target, "template");
    }
    let mut resolved = alert_of(Applied, "MARKETING");
    resolved.state = AlertState::Resolved;
    assert_eq!(suggest(&resolved).action, ActionKind::None);
}

fn quality_alert(from: Option<QualityRating>, to: QualityRating) -> Alert {
    let s = PhoneQualityChanged {
        workspace_id: WS.into(),
        waba_id: "1001".into(),
        phone_number_id: "2001".into(),
        display_phone_number: Some("+1 555-0100".into()),
        verified_name: Some("Acme".into()),
        kind: QualityChangeKind::Downgrade,
        from_rating: from,
        to_rating: to,
        detected_at: T0,
        revision: 3,
        first_seen: false,
    };
    Alert::from_quality("q1".into(), "sig", &s, from, T0)
}

#[test]
fn quality_downgrade_suggests_reviewing_the_phone_number() {
    use QualityRating::*;
    let alert = quality_alert(Some(Yellow), Red);
    let p = json_of(&message_for(&alert), T0 + 5);

    assert_eq!(p["event"], "alert.opened");
    assert_eq!(p["advisory"], true);
    assert_eq!(
        p["suggested_action"],
        json!({"action": "review", "target": "phone_number", "reason": "quality_dropped_to_red"})
    );
    assert_eq!(
        p["scope"],
        json!({
            "waba_id": "1001", "template_id": null, "template_name": null,
            "template_language": null, "phone_number_id": "2001",
            "display_phone_number": "+1 555-0100"
        })
    );
    assert_eq!(p["alert"]["type"], "quality_downgrade");
    assert_eq!(p["alert"]["severity"], "critical");
    assert_eq!(
        p["facts"],
        json!({
            "from_quality": "YELLOW", "to_quality": "RED",
            "detected_at": "2027-01-15T10:00:00Z", "first_seen": false
        })
    );
    assert!(!p["playbook"]["steps"].as_array().unwrap().is_empty());

    let s = suggest(&quality_alert(Some(Green), Yellow));
    assert_eq!(
        (s.action, s.target, s.reason),
        (
            ActionKind::Review,
            "phone_number",
            "quality_dropped_to_yellow"
        )
    );
    let first = json_of(&message_for(&quality_alert(None, Yellow)), T0);
    assert_eq!(first["facts"]["from_quality"], Value::Null);

    let mut recovered = quality_alert(Some(Green), Red);
    recovered.state = AlertState::Resolved;
    let s = suggest(&recovered);
    assert_eq!((s.action, s.target), (ActionKind::None, "phone_number"));
}

#[test]
fn a_workspace_budget_alert_has_a_null_waba_id_in_its_scope() {
    let mut s = BudgetThresholdReached {
        workspace_id: WS.into(),
        local_date: "2027-01-15".into(),
        scope: BudgetScope::Workspace,
        waba_id: None,
        threshold: BudgetThresholdLevel::Warning,
        threshold_percent: 80,
        budget_currency: "USD".into(),
        budget_micros: 100_000_000,
        spent_micros: 82_400_000,
        conversion_missing: false,
        detected_at: T0,
    };
    let alert = Alert::from_budget("a1".into(), "sig", &s, T0);
    let p = json_of(&message_for(&alert), T0 + 5);

    assert_eq!(p["alert"]["type"], "budget_warning");
    assert_eq!(p["suggested_action"]["target"], "budget");
    // Wire doc: non-applicable scope fields are `null`, never `""`.
    assert_eq!(
        p["scope"],
        json!({
            "waba_id": null, "template_id": null, "template_name": null,
            "template_language": null, "phone_number_id": null,
            "display_phone_number": null
        })
    );

    // A WABA-scope Budget Alert still carries its WABA id.
    s.scope = BudgetScope::Waba;
    s.waba_id = Some("1001".into());
    let alert = Alert::from_budget("a2".into(), "sig2", &s, T0);
    let p = json_of(&message_for(&alert), T0 + 5);
    assert_eq!(p["scope"]["waba_id"], "1001");
}

#[test]
fn the_test_message_has_no_alert_and_suggests_nothing() {
    let renderer = CatalogRenderer::new(Catalog::embedded().unwrap());
    let m = renderer.test_message("vi", "n8n");
    let p = json_of(&m, T0);
    assert_eq!(p["event"], "test");
    assert_eq!(p["id"], format!("test-{T0}"));
    assert_eq!(p["advisory"], true);
    assert_eq!(p["alert"], Value::Null);
    assert_eq!(p["scope"], Value::Null);
    assert_eq!(p["playbook"], Value::Null);
    assert_eq!(p["suggested_action"]["action"], "none");
    assert_eq!(p["locale"], "vi");
}

#[test]
fn signature_is_hmac_sha256_hex_of_timestamp_dot_body() {
    let body = r#"{"hello":"world"}"#;
    assert_eq!(
        sign(SECRET, T0, body),
        "v1=9dc88f4e8a69304f04537f4b3ca6f9384a442cac5a9e63c7cc1953924fb94154"
    );
    let h = headers(SECRET, "a1", "alert.opened", T0, body);
    let get = |n: &str| h.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    assert_eq!(get(TIMESTAMP_HEADER), Some("1800007200"));
    assert_eq!(get(SIGNATURE_HEADER), Some(sign(SECRET, T0, body).as_str()));
    assert_eq!(get(EVENT_HEADER), Some("alert.opened"));
    assert_eq!(get(ID_HEADER), Some("a1"));
}

#[test]
fn verify_accepts_fresh_signatures_and_refuses_tampering_wrong_secrets_and_replays() {
    let body = r#"{"a":1}"#;
    let sig = sign(SECRET, T0, body);
    let ts = T0.to_string();
    assert_eq!(verify(SECRET, &ts, &sig, body, T0 + 10), Ok(()));
    assert_eq!(
        verify(SECRET, &ts, &sig, body, T0 + REPLAY_WINDOW_SECS),
        Ok(())
    );
    assert_eq!(
        verify(SECRET, &ts, &sig, body, T0 + REPLAY_WINDOW_SECS + 1),
        Err(VerifyError::Expired)
    );
    assert_eq!(
        verify(SECRET, &ts, &sig, body, T0 - REPLAY_WINDOW_SECS - 1),
        Err(VerifyError::Expired)
    );
    assert_eq!(
        verify(SECRET, &ts, &sig, r#"{"a":2}"#, T0),
        Err(VerifyError::Mismatch)
    );
    assert_eq!(
        verify("whsec_other", &ts, &sig, body, T0),
        Err(VerifyError::Mismatch)
    );
    // A signature for another time does not fit this timestamp.
    let later = (T0 + 1).to_string();
    assert_eq!(
        verify(SECRET, &later, &sig, body, T0),
        Err(VerifyError::Mismatch)
    );
    assert_eq!(
        verify(SECRET, "soon", &sig, body, T0),
        Err(VerifyError::Malformed)
    );
    assert_eq!(
        verify(SECRET, &ts, "sha256=abc", body, T0),
        Err(VerifyError::Malformed)
    );
}

// --- the Channel's signing secret ---

struct Secrets(Mutex<u32>);

impl SecretGenerator for Secrets {
    fn signing_secret(&self) -> String {
        let mut n = self.0.lock().unwrap();
        *n += 1;
        format!("whsec_fake{n:054}")
    }
}

struct NoTelegram;

#[async_trait]
impl TelegramLinks for NoTelegram {
    fn available(&self) -> bool {
        false
    }
    async fn start(
        &self,
        _: &str,
        _: i64,
    ) -> Result<alerts::domain::entities::telegram_link::TelegramLink, StoreError> {
        Err(StoreError::Storage("off".into()))
    }
    async fn check(
        &self,
        _: &str,
        _: &str,
        _: i64,
    ) -> Result<alerts::domain::entities::telegram_link::LinkState, StoreError> {
        Ok(alerts::domain::entities::telegram_link::LinkState::NotFound)
    }
    async fn consume(&self, _: &str) {}
}

const HOOK: &str = "https://n8n.acme.example/webhook/3f2a9c";

fn secret_of(a: &Option<Address>) -> String {
    match a {
        Some(Address::ActionWebhook { signing_secret, .. }) => signing_secret.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn each_action_webhook_gets_its_own_secret_kept_on_edits_and_replaced_on_rotation() {
    let repo = DbChannels::new(
        Db::memory(),
        Arc::new(Keyring::parse(common::seam1::KEYRING).unwrap()),
    );
    let urls = NotifierWebhookUrls { unchecked: false };
    let secrets = Secrets(Mutex::new(0));
    let deps = ChannelDeps {
        repo: &repo,
        urls: &urls,
        telegram: &NoTelegram,
        secrets: &secrets,
    };
    let patch = |url: &str| ChannelPatch {
        name: Some("n8n".into()),
        target: Some(TargetInput::WebhookUrl(url.into())),
        ..Default::default()
    };
    let a = create_channel(&deps, WS, ChannelKind::ActionWebhook, patch(HOOK), "c1", T0)
        .await
        .unwrap();
    let b = create_channel(&deps, WS, ChannelKind::ActionWebhook, patch(HOOK), "c2", T0)
        .await
        .unwrap();
    let first = secret_of(&a.address);
    assert!(first.starts_with("whsec_"));
    assert_ne!(first, secret_of(&b.address));
    assert_eq!(a.masked_target().unwrap(), "n8n.acme.example/…2a9c");

    // Internal or plain-http URLs are refused.
    for bad in [
        "http://n8n.acme.example/x",
        "https://169.254.169.254/x",
        "https://localhost/x",
    ] {
        assert!(matches!(
            create_channel(&deps, WS, ChannelKind::ActionWebhook, patch(bad), "c3", T0).await,
            Err(ChannelError::InvalidWebhookUrl)
        ));
    }

    // A new URL keeps the secret; stored sealed and read back.
    let moved = update_channel(
        &deps,
        WS,
        "c1",
        ChannelPatch {
            target: Some(TargetInput::WebhookUrl(
                "https://hook.eu1.make.com/abc".into(),
            )),
            ..Default::default()
        },
        T0 + 60,
    )
    .await
    .unwrap();
    assert_eq!(secret_of(&moved.address), first);
    let stored = repo.get(WS, "c1").await.unwrap().unwrap().item;
    assert_eq!(secret_of(&stored.address), first);

    // Rotation: a new secret at once, the old one is gone.
    let rotated = rotate_signing_secret(&deps, WS, "c1", T0 + 120)
        .await
        .unwrap();
    let next = secret_of(&rotated.address);
    assert_ne!(next, first);
    assert_eq!(
        secret_of(&repo.get(WS, "c1").await.unwrap().unwrap().item.address),
        next
    );
    assert!(matches!(
        rotate_signing_secret(&deps, WS, "nope", T0).await,
        Err(ChannelError::NotFound)
    ));
    assert!(matches!(
        rotate_signing_secret(&deps, WS, "owner-email", T0).await,
        Err(ChannelError::NotEditable)
    ));
}

#[test]
fn reclassification_facts_carry_cost_impact_when_known() {
    let mut s = signal(ReclassificationKind::Applied, "MARKETING", 2);
    s.cost_impact = Some(CostImpact {
        period_days: 30,
        volume: 500,
        volume_source: VolumeSource::Webhook,
        currency: "USD".into(),
        gap_min_micros: 21_600,
        gap_max_micros: 21_600,
        min_micros: 10_800_000,
        max_micros: 10_800_000,
        converted: false,
        rate_date: None,
    });
    let alert = Alert::from_reclassification("a1".into(), "sig", &s, T0);
    let p = json_of(&message_for(&alert), T0 + 5);
    assert_eq!(p["facts"]["cost_impact"]["min_micros"], 10_800_000);
    assert_eq!(p["facts"]["cost_impact"]["volume"], 500);
    assert_eq!(p["facts"]["cost_impact"]["volume_source"], "webhook");
    assert!(p["alert"]["summary"].as_str().unwrap().contains("10.8 USD"));
}

#[test]
fn reclassification_facts_omit_cost_impact_when_unknown() {
    let alert = alert_of(ReclassificationKind::Applied, "MARKETING");
    let p = json_of(&message_for(&alert), T0 + 5);
    assert!(p["facts"].get("cost_impact").is_none());
    let summary = p["alert"]["summary"].as_str().unwrap();
    assert!(summary.contains("Cost impact unknown"));
    // Without a recorded reason the copy stays the volume one.
    assert!(summary.contains("volume for the last 30 days is not known yet"));
}

#[test]
fn the_unknown_copy_says_which_fact_was_missing() {
    // Volume unknown: the reason is recorded on the signal.
    let mut s = signal(ReclassificationKind::Applied, "MARKETING", 2);
    s.cost_impact_unknown = Some(CostImpactUnknown::Volume);
    let alert = Alert::from_reclassification("a1".into(), "sig", &s, T0);
    let summary = json_of(&message_for(&alert), T0 + 5)["alert"]["summary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(summary.contains("Cost impact unknown"));
    assert!(summary.contains("volume for the last 30 days is not known yet"));

    // Volume known but no Rate Card gap: the copy names the gap, not the volume.
    let mut s = signal(ReclassificationKind::Applied, "MARKETING", 2);
    s.cost_impact_unknown = Some(CostImpactUnknown::Gap);
    let alert = Alert::from_reclassification("a2".into(), "sig", &s, T0);
    let summary = json_of(&message_for(&alert), T0 + 5)["alert"]["summary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(summary.contains("Cost impact unknown"));
    assert!(summary.contains("no Rate Card price gap"));
}
