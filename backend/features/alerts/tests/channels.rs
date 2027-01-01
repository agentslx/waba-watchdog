//! Seam 2: Channel settings (`usecases::manage_channels`), routing per
//! Alert type (`channel::route`), Telegram link codes, the test send.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use alerts::data::channels_impl::{DbChannels, NotifierWebhookUrls, RandomSecrets};
use alerts::data::renderer::CatalogRenderer;
use alerts::domain::entities::alert::{Alert, AlertKind};
use alerts::domain::entities::channel::{
    Address, Channel, ChannelKind, ChannelSettings, OWNER_EMAIL, ResolvedChannel, mask_webhook_url,
    route,
};
use alerts::domain::entities::delivery::SendOutcome;
use alerts::domain::entities::telegram_link::{LinkState, TelegramLink, start_code};
use alerts::domain::entities::threshold::{
    RECLASSIFICATION_NOTIFY_FIRST_SEEN, REGISTRY, ThresholdValue, delivers, resolve,
};
use alerts::domain::repositories::{
    ChannelDirectory, ChannelRepository, StoreError, TelegramLinks,
};
use alerts::domain::usecases::manage_channels::{
    ChannelDeps, ChannelError, ChannelPatch, MAX_CHANNELS, TEST_COOLDOWN_SECS, TargetInput,
    TestDeps, create_channel, delete_channel, list_channels, send_test, update_channel,
    valid_email,
};
use async_trait::async_trait;
use common::*;
use infra_cipher::Keyring;
use infra_db::Db;
use infra_i18n::Catalog;

const KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const SLACK: &str = "https://hooks.slack.com/services/T000/B000/abcdWXYZ";
const DISCORD: &str = "https://discord.com/api/webhooks/123/tokenEND9";

/// Telegram linking without a bot: codes are linked by the test.
#[derive(Default)]
struct FakeTelegram {
    off: bool,
    linked: Mutex<Vec<(String, String)>>,
    consumed: Mutex<Vec<String>>,
}

#[async_trait]
impl TelegramLinks for FakeTelegram {
    fn available(&self) -> bool {
        !self.off
    }

    async fn start(&self, _ws: &str, now: i64) -> Result<TelegramLink, StoreError> {
        Ok(TelegramLink {
            code: "c0de0000000000000000".into(),
            chat_url: String::new(),
            group_url: String::new(),
            expires_at: now + 1800,
        })
    }

    async fn check(&self, _ws: &str, code: &str, _now: i64) -> Result<LinkState, StoreError> {
        Ok(
            match self.linked.lock().unwrap().iter().find(|(c, _)| c == code) {
                Some((_, chat)) => LinkState::Linked {
                    chat_id: chat.clone(),
                    chat_title: "Ops".into(),
                },
                None if code.starts_with("pending") => LinkState::Pending,
                None => LinkState::NotFound,
            },
        )
    }

    async fn consume(&self, code: &str) {
        self.consumed.lock().unwrap().push(code.to_owned());
    }
}

struct World {
    repo: DbChannels,
    urls: NotifierWebhookUrls,
    telegram: FakeTelegram,
}

fn world() -> World {
    World {
        repo: DbChannels::new(Db::memory(), Arc::new(Keyring::parse(KEYRING).unwrap())),
        urls: NotifierWebhookUrls { unchecked: false },
        telegram: FakeTelegram::default(),
    }
}

fn named(name: &str, target: TargetInput) -> ChannelPatch {
    ChannelPatch {
        name: Some(name.into()),
        target: Some(target),
        ..Default::default()
    }
}

impl World {
    fn deps(&self) -> ChannelDeps<'_> {
        ChannelDeps {
            repo: &self.repo,
            urls: &self.urls,
            telegram: &self.telegram,
            secrets: &RandomSecrets,
        }
    }

    async fn add(
        &self,
        kind: ChannelKind,
        patch: ChannelPatch,
        id: &str,
    ) -> Result<ChannelSettings, ChannelError> {
        create_channel(&self.deps(), WS, kind, patch, id, T0).await
    }
}

fn alert(kind: AlertKind) -> Alert {
    let s = match kind {
        AlertKind::ReclassificationImpending => impending(1),
        AlertKind::ReclassificationApplied => applied(1),
        AlertKind::QualityDowngrade => {
            use shared_entities::phone_quality::{
                PhoneQualityChanged, QualityChangeKind, QualityRating,
            };
            let q = PhoneQualityChanged {
                workspace_id: WS.into(),
                waba_id: "1001".into(),
                phone_number_id: "2001".into(),
                display_phone_number: None,
                verified_name: None,
                kind: QualityChangeKind::Downgrade,
                from_rating: Some(QualityRating::Green),
                to_rating: QualityRating::Red,
                detected_at: T0,
                revision: 2,
                first_seen: false,
            };
            return Alert::from_quality("a1".into(), "sig", &q, q.from_rating, T0);
        }
        AlertKind::BudgetWarning | AlertKind::BudgetExceeded => {
            let threshold = if kind == AlertKind::BudgetExceeded {
                shared_entities::budget::BudgetThresholdLevel::Exceeded
            } else {
                shared_entities::budget::BudgetThresholdLevel::Warning
            };
            let b = shared_entities::budget::BudgetThresholdReached {
                workspace_id: WS.into(),
                local_date: "2027-01-15".into(),
                scope: shared_entities::budget::BudgetScope::Workspace,
                waba_id: None,
                threshold,
                threshold_percent: if kind == AlertKind::BudgetExceeded {
                    100
                } else {
                    80
                },
                budget_currency: "USD".into(),
                budget_micros: 100_000_000,
                spent_micros: 90_000_000,
                conversion_missing: false,
                detected_at: T0,
            };
            return Alert::from_budget("a1".into(), "sig", &b, T0);
        }
        AlertKind::FrequencyCap => {
            let s = shared_entities::frequency_cap::FrequencyCapCounted {
                workspace_id: WS.into(),
                waba_id: "1001".into(),
                occurred_at: T0,
                window_start: T0,
                window_minutes: 15,
                count: 20,
            };
            return Alert::from_frequency_cap("a1".into(), "sig", &s, T0);
        }
    };
    Alert::from_reclassification("a1".into(), "sig", &s, T0)
}

#[test]
fn routing_sends_each_alert_type_only_to_the_channels_that_take_it() {
    let all = Channel::owner_email();
    let applied_only = Channel {
        id: "c1".into(),
        kind: ChannelKind::Slack,
        locale: None,
        alert_types: Some(vec![AlertKind::ReclassificationApplied]),
    };
    let paused = Channel {
        id: "c2".into(),
        kind: ChannelKind::Telegram,
        locale: Some("vi".into()),
        alert_types: Some(vec![]),
    };
    let channels = vec![all.clone(), applied_only.clone(), paused];
    let ids =
        |a: &Alert| -> Vec<String> { route(a, &channels).into_iter().map(|c| c.id).collect() };
    assert_eq!(
        ids(&alert(AlertKind::ReclassificationImpending)),
        vec![OWNER_EMAIL]
    );
    assert_eq!(
        ids(&alert(AlertKind::ReclassificationApplied)),
        vec![OWNER_EMAIL, "c1"]
    );
    // Quality Alerts (ticket 27) follow the same per-Channel routing.
    assert_eq!(ids(&alert(AlertKind::QualityDowngrade)), vec![OWNER_EMAIL]);
    // Whether an Alert goes to Channels at all is the Alert Thresholds'
    // call, before routing: first-read Alerts only with
    // `reclassification_notify_first_seen`; then routing per Channel applies.
    let mut first = applied(1);
    first.first_seen = true;
    let a = Alert::from_reclassification("a2".into(), "sig2", &first, T0);
    assert!(!delivers(
        &a,
        &resolve(REGISTRY, &BTreeMap::new(), &BTreeMap::new())
    ));
    let on = BTreeMap::from([(
        RECLASSIFICATION_NOTIFY_FIRST_SEEN.to_owned(),
        ThresholdValue::Bool(true),
    )]);
    assert!(delivers(&a, &resolve(REGISTRY, &BTreeMap::new(), &on)));
    assert_eq!(ids(&a), vec![OWNER_EMAIL, "c1"]);
}

#[test]
fn the_channel_language_wins_over_the_recipient_language() {
    let mut c = ResolvedChannel {
        channel: Channel::owner_email(),
        address: Address::Email {
            to: "o@acme.example".into(),
        },
        recipient_locale: Some("pt-BR".into()),
    };
    assert_eq!(c.locale(), "pt-BR");
    c.channel.locale = Some("zh-CN".into());
    assert_eq!(c.locale(), "zh-CN");
    c.channel.locale = None;
    c.recipient_locale = None;
    assert_eq!(c.locale(), "en");
}

#[test]
fn webhook_urls_are_masked_and_hidden_from_debug_output() {
    assert_eq!(mask_webhook_url(SLACK), "hooks.slack.com/…WXYZ");
    let a = Address::Slack {
        webhook_url: SLACK.into(),
    };
    assert!(!format!("{a:?}").contains("abcdWXYZ"));
    assert!(!format!("{:?}", TargetInput::WebhookUrl(SLACK.into())).contains("abcd"));
}

#[test]
fn telegram_start_messages_carry_the_code() {
    let code = "0123456789abcdef0123";
    assert_eq!(start_code(&format!("/start {code}")), Some(code));
    assert_eq!(
        start_code(&format!("/start@WatchdogBot {code}")),
        Some(code)
    );
    assert_eq!(start_code("/start"), None);
    assert_eq!(start_code("/start short"), None);
    assert_eq!(start_code(&format!("/help {code}")), None);
    assert_eq!(start_code(&format!("/start {code} extra")), None);
}

#[test]
fn email_addresses_are_checked_plainly() {
    for ok in ["ops@acme.example", "a.b+alerts@sub.acme.co"] {
        assert!(valid_email(ok), "{ok}");
    }
    for bad in [
        "",
        "ops",
        "ops@acme",
        "@acme.example",
        "ops@@acme.example",
        "ops @acme.example",
        "ops@acme..example",
        "Ops <ops@acme.example>",
    ] {
        assert!(!valid_email(bad), "{bad}");
    }
}

#[tokio::test]
async fn the_owner_email_is_always_first_and_added_channels_follow_oldest_first() {
    let w = world();
    let list = list_channels(&w.repo, WS, true).await.unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].channel.is_owner_email());
    assert_eq!(list[0].channel.alert_types, None);

    w.add(
        ChannelKind::Email,
        named("Ops", TargetInput::Email(" Ops@Acme.Example ".into())),
        "b",
    )
    .await
    .unwrap();
    let mut later = named("Slack", TargetInput::WebhookUrl(SLACK.into()));
    later.locale = Some(Some("pt-br".into()));
    create_channel(&w.deps(), WS, ChannelKind::Slack, later, "a", T0 + 5)
        .await
        .unwrap();

    let list = list_channels(&w.repo, WS, true).await.unwrap();
    let ids: Vec<&str> = list.iter().map(|s| s.channel.id.as_str()).collect();
    assert_eq!(ids, vec![OWNER_EMAIL, "b", "a"]);
    assert_eq!(
        list[1].address,
        Some(Address::Email {
            to: "ops@acme.example".into()
        })
    );
    // Locale tags are normalized to the launch spelling.
    assert_eq!(list[2].channel.locale.as_deref(), Some("pt-BR"));
    // The webhook URL is stored sealed and read back whole.
    assert_eq!(
        list[2].address,
        Some(Address::Slack {
            webhook_url: SLACK.into()
        })
    );
    assert_eq!(list[2].masked_target().unwrap(), "hooks.slack.com/…WXYZ");
    // Flag off: the owner email only.
    assert_eq!(list_channels(&w.repo, WS, false).await.unwrap().len(), 1);
}

#[tokio::test]
async fn bad_settings_are_refused_with_a_reason() {
    let w = world();
    let cases: Vec<(ChannelKind, ChannelPatch, &str)> = vec![
        (
            ChannelKind::Email,
            named("  ", TargetInput::Email("ops@acme.example".into())),
            "invalid_channel_name",
        ),
        (
            ChannelKind::Email,
            named(
                &"x".repeat(61),
                TargetInput::Email("ops@acme.example".into()),
            ),
            "invalid_channel_name",
        ),
        (
            ChannelKind::Email,
            named("Ops", TargetInput::Email("not-an-email".into())),
            "invalid_email",
        ),
        (
            ChannelKind::Email,
            ChannelPatch {
                locale: Some(Some("fr".into())),
                ..named("Ops", TargetInput::Email("ops@acme.example".into()))
            },
            "invalid_locale",
        ),
        (
            ChannelKind::Email,
            ChannelPatch {
                alert_types: Some(Some(vec!["budget_exploded".into()])),
                ..named("Ops", TargetInput::Email("ops@acme.example".into()))
            },
            "invalid_alert_type",
        ),
        // SSRF guard: only the Channel's own webhook host and path, https.
        (
            ChannelKind::Slack,
            named(
                "S",
                TargetInput::WebhookUrl("http://hooks.slack.com/services/x".into()),
            ),
            "invalid_webhook_url",
        ),
        (
            ChannelKind::Slack,
            named(
                "S",
                TargetInput::WebhookUrl("https://169.254.169.254/latest".into()),
            ),
            "invalid_webhook_url",
        ),
        (
            ChannelKind::Slack,
            named("S", TargetInput::WebhookUrl(DISCORD.into())),
            "invalid_webhook_url",
        ),
        (
            ChannelKind::Discord,
            named(
                "D",
                TargetInput::WebhookUrl("https://discord.com.evil.example/api/webhooks/1/x".into()),
            ),
            "invalid_webhook_url",
        ),
        (
            ChannelKind::Slack,
            named("S", TargetInput::Email("ops@acme.example".into())),
            "invalid_channel",
        ),
        (
            ChannelKind::Telegram,
            named(
                "T",
                TargetInput::TelegramLink("unknown0000000000000".into()),
            ),
            "telegram_link_not_found",
        ),
        (
            ChannelKind::Telegram,
            named(
                "T",
                TargetInput::TelegramLink("pending0000000000000".into()),
            ),
            "telegram_link_pending",
        ),
    ];
    for (kind, patch, code) in cases {
        let err = w.add(kind, patch, "x").await.unwrap_err();
        assert_eq!(err.code(), code);
    }
    assert_eq!(list_channels(&w.repo, WS, true).await.unwrap().len(), 1);
}

#[tokio::test]
async fn discord_accepts_both_webhook_hosts() {
    let w = world();
    for (i, url) in [DISCORD, "https://discordapp.com/api/webhooks/9/tok"]
        .into_iter()
        .enumerate()
    {
        w.add(
            ChannelKind::Discord,
            named("D", TargetInput::WebhookUrl(url.into())),
            &format!("d{i}"),
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a_linked_telegram_chat_becomes_the_channel_and_its_code_is_used_up() {
    let w = world();
    let code = "linked00000000000000";
    w.telegram
        .linked
        .lock()
        .unwrap()
        .push((code.into(), "-100777".into()));
    let s = w
        .add(
            ChannelKind::Telegram,
            named("Ops chat", TargetInput::TelegramLink(code.into())),
            "t",
        )
        .await
        .unwrap();
    assert_eq!(
        s.address,
        Some(Address::Telegram {
            chat_id: "-100777".into()
        })
    );
    assert_eq!(s.masked_target().unwrap(), "Ops");
    assert_eq!(*w.telegram.consumed.lock().unwrap(), vec![code.to_owned()]);
}

#[tokio::test]
async fn telegram_is_refused_while_the_bot_is_not_configured() {
    let mut w = world();
    w.telegram.off = true;
    let err = w
        .add(
            ChannelKind::Telegram,
            named(
                "T",
                TargetInput::TelegramLink("linked00000000000000".into()),
            ),
            "t",
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), "telegram_unavailable");
}

#[tokio::test]
async fn a_workspace_has_at_most_twenty_channels() {
    let w = world();
    for i in 1..MAX_CHANNELS {
        w.add(
            ChannelKind::Email,
            named("E", TargetInput::Email(format!("e{i}@acme.example"))),
            &format!("c{i:02}"),
        )
        .await
        .unwrap();
    }
    let err = w
        .add(
            ChannelKind::Email,
            named("E", TargetInput::Email("last@acme.example".into())),
            "last",
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), "channel_limit_reached");
}

#[tokio::test]
async fn the_owner_email_changes_routing_and_language_only_and_stays() {
    let w = world();
    let changed = update_channel(
        &w.deps(),
        WS,
        OWNER_EMAIL,
        ChannelPatch {
            locale: Some(Some("vi".into())),
            alert_types: Some(Some(vec!["reclassification_applied".into()])),
            ..Default::default()
        },
        T0,
    )
    .await
    .unwrap();
    assert_eq!(changed.channel.locale.as_deref(), Some("vi"));
    let list = list_channels(&w.repo, WS, true).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].channel.alert_types,
        Some(vec![AlertKind::ReclassificationApplied])
    );

    // Back to every type, language cleared.
    let back = update_channel(
        &w.deps(),
        WS,
        OWNER_EMAIL,
        ChannelPatch {
            locale: Some(None),
            alert_types: Some(None),
            ..Default::default()
        },
        T0 + 1,
    )
    .await
    .unwrap();
    assert_eq!(back.channel, Channel::owner_email());

    for patch in [
        ChannelPatch {
            name: Some("Boss".into()),
            ..Default::default()
        },
        ChannelPatch {
            target: Some(TargetInput::Email("x@acme.example".into())),
            ..Default::default()
        },
    ] {
        let err = update_channel(&w.deps(), WS, OWNER_EMAIL, patch, T0)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "channel_not_editable");
    }
    let err = delete_channel(&w.repo, WS, OWNER_EMAIL).await.unwrap_err();
    assert_eq!(err.code(), "channel_not_removable");
}

#[tokio::test]
async fn an_added_channel_changes_and_goes() {
    let w = world();
    w.add(
        ChannelKind::Slack,
        named("Slack", TargetInput::WebhookUrl(SLACK.into())),
        "s",
    )
    .await
    .unwrap();
    let new_url = "https://hooks.slack.com/services/T1/B1/newTOKEN";
    let s = update_channel(
        &w.deps(),
        WS,
        "s",
        ChannelPatch {
            name: Some(" #ops ".into()),
            target: Some(TargetInput::WebhookUrl(new_url.into())),
            ..Default::default()
        },
        T0 + 10,
    )
    .await
    .unwrap();
    assert_eq!(s.name, "#ops");
    assert_eq!(s.updated_at, T0 + 10);
    let stored = w.repo.get(WS, "s").await.unwrap().unwrap().item;
    assert_eq!(
        stored.address,
        Some(Address::Slack {
            webhook_url: new_url.into()
        })
    );
    delete_channel(&w.repo, WS, "s").await.unwrap();
    let err = delete_channel(&w.repo, WS, "s").await.unwrap_err();
    assert_eq!(err.code(), "channel_not_found");
    let err = update_channel(&w.deps(), WS, "s", ChannelPatch::default(), T0)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "channel_not_found");
}

/// Resolves one stored email Channel (for the test send).
struct OneChannel;

#[async_trait]
impl ChannelDirectory for OneChannel {
    async fn channels(&self, _ws: &str) -> Result<Vec<Channel>, StoreError> {
        Ok(vec![])
    }

    async fn resolve(&self, _ws: &str, id: &str) -> Result<Option<ResolvedChannel>, StoreError> {
        Ok((id == "e").then(|| ResolvedChannel {
            channel: Channel {
                id: "e".into(),
                kind: ChannelKind::Email,
                locale: Some("es-419".into()),
                alert_types: None,
            },
            address: Address::Email {
                to: "ops@acme.example".into(),
            },
            recipient_locale: None,
        }))
    }
}

#[tokio::test]
async fn a_test_send_goes_out_in_the_channel_language_once_per_cooldown() {
    let w = world();
    let renderer = CatalogRenderer::new(Catalog::embedded().unwrap());
    let sender = ScriptedSender::default();
    let deps = TestDeps {
        repo: &w.repo as &dyn ChannelRepository,
        channels: &OneChannel,
        texts: &renderer,
        sender: &sender,
    };
    let out = send_test(&deps, WS, "e", "Ops", T0).await.unwrap();
    assert_eq!(out, SendOutcome::Delivered);
    let sent = sender.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.locale, "es-419");
    assert!(sent[0].1.title.contains("prueba"), "{}", sent[0].1.title);
    assert!(sent[0].1.body.contains("“Ops”"), "{}", sent[0].1.body);

    let again = send_test(&deps, WS, "e", "Ops", T0 + 5).await.unwrap_err();
    assert_eq!(again.code(), "channel_test_cooldown");
    send_test(&deps, WS, "e", "Ops", T0 + TEST_COOLDOWN_SECS + 1)
        .await
        .unwrap();
    assert_eq!(sender.sent().len(), 2);
    let gone = send_test(&deps, WS, "nope", "X", T0).await.unwrap_err();
    assert_eq!(gone.code(), "channel_not_found");
}
