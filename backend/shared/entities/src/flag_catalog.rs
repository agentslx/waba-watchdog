//! The product's feature flags (WABA Watchdog). Product code: the
//! mechanism is [`crate::flags`].
//!
//! Rules: every new user-facing product feature gets an entry here (admin
//! tools do not). Every LLM-backed feature is `costly` and defaults off.
//! Descriptions: `flags.catalog.<name>` in the admin portal catalogs.

use crate::flags::{FlagDef, FlagScope};

/// Rule-based Lint of Template drafts (ticket 35).
pub const LINT_RULES: &str = "lint_rules";
/// LLM review on top of the Lint rules (ticket 36).
pub const AI_LINT: &str = "ai_lint";
/// Template monitoring: Template polling, Reclassification detection,
/// flagged Templates and Template history (ticket 22).
pub const TEMPLATE_MONITORING: &str = "template_monitoring";
/// Connect a WABA in Polling Data Mode (ticket 20).
pub const WABA_CONNECTIONS: &str = "waba_connections";
/// Webhook Data Mode onboarding (ticket 21).
pub const WEBHOOK_MODE: &str = "webhook_mode";
/// Tech Provider Data Mode, Meta one-click signup (ticket 41).
pub const TECH_PROVIDER: &str = "tech_provider";
/// Appeal Pack export (ticket 37).
pub const APPEAL_PACK: &str = "appeal_pack";
/// LLM-drafted appeal text in the Appeal Pack (ticket 37).
pub const APPEAL_PACK_AI_TEXT: &str = "appeal_pack_ai_text";
/// BSP Reconciliation of a BSP invoice (ticket 39).
pub const BSP_RECONCILIATION: &str = "bsp_reconciliation";
/// Alerts: Alerts from signals, Playbooks, delivery to Channels, Alerts
/// page (ticket 23).
pub const ALERTS: &str = "alerts";
/// Phone Number Quality Rating monitoring: hourly poll, quality webhooks,
/// downgrade Alerts that resolve on recovery (ticket 27).
pub const QUALITY_MONITORING: &str = "quality_monitoring";
/// Daily Budgets per Workspace or WABA and Budget Alerts at 80%/100%
/// (ticket 32).
pub const BUDGETS: &str = "budgets";

/// Alert Channels beyond the owner email: Slack, Discord, Telegram, email
/// recipients, routing per Alert type, per-Channel language (ticket 25).
pub const ALERT_CHANNELS: &str = "alert_channels";
/// Action Webhook Channels: a signed, advisory JSON POST with a suggested
/// action to the customer's automation (ticket 26; on top of
/// `alert_channels`).
pub const ACTION_WEBHOOK: &str = "action_webhook";

const fn basic(name: &'static str) -> FlagDef {
    FlagDef {
        name,
        default: true,
        scope: FlagScope::Workspace,
        client_visible: true,
        costly: false,
    }
}

const fn llm(name: &'static str) -> FlagDef {
    FlagDef {
        name,
        default: false,
        scope: FlagScope::Workspace,
        client_visible: true,
        costly: true,
    }
}

pub const CATALOG: &[FlagDef] = &[
    basic(LINT_RULES),
    llm(AI_LINT),
    basic(WABA_CONNECTIONS),
    basic(TEMPLATE_MONITORING),
    basic(WEBHOOK_MODE),
    // Needs Meta's Tech Provider approval first: off until then.
    FlagDef {
        default: false,
        ..basic(TECH_PROVIDER)
    },
    basic(APPEAL_PACK),
    llm(APPEAL_PACK_AI_TEXT),
    basic(BSP_RECONCILIATION),
    basic(ALERTS),
    basic(QUALITY_MONITORING),
    basic(BUDGETS),
    basic(ALERT_CHANNELS),
    basic(ACTION_WEBHOOK),
];
