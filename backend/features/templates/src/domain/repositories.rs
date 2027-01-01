use async_trait::async_trait;
use shared_entities::cost_impact::{FxSnapshot, RateCardSnapshot};
use shared_entities::entitlements::{Entitlements, EntitlementsChanged};

use crate::domain::entities::analytics::{
    AnalyticsConsent, AnalyticsPoint, AnalyticsTarget, MetaToken, VolumeDay,
};

use crate::domain::entities::appeal_pack::{AppealDraft, ObservationFact};
use crate::domain::entities::lint::{LintLanguage, LintRule};
use crate::domain::entities::review::{LintReview, ReviewStatus};
use crate::domain::entities::template_state::{
    Detection, ObservedTemplate, Revision, TemplateRecord,
};
use crate::domain::usecases::llm_review::ReviewPrompt;
use shared_entities::reclassification::ReclassificationDetected;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Another writer changed the same item meanwhile.
    #[error("changed concurrently")]
    Conflict,
    #[error("storage error: {0}")]
    Storage(String),
}

/// Who changed a rule, for the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleChange {
    /// Value before (`None`: a new rule).
    pub before: Option<LintRule>,
    pub by_id: String,
    pub by_email: String,
    pub reason: Option<String>,
    pub now: i64,
}

/// Lint rules per language. A language never read before is seeded with
/// [`crate::domain::entities::default_rules::default_rules`] once; rules
/// the operator deletes stay deleted.
#[async_trait]
pub trait LintRuleRepository: Send + Sync {
    /// Every rule of `language` (enabled or not), by id.
    async fn rules(&self, language: LintLanguage) -> Result<Vec<LintRule>, StoreError>;
    /// Creates or replaces the rule and writes the audit entry, all-or-nothing.
    /// `Conflict` when the stored rule is no longer `change.before`.
    async fn save(&self, rule: &LintRule, change: &RuleChange) -> Result<(), StoreError>;
    /// Deletes `change.before` and writes the audit entry, all-or-nothing.
    async fn delete(&self, change: &RuleChange) -> Result<(), StoreError>;
}

/// Lints run per Workspace and month.
#[async_trait]
pub trait LintUsageRepository: Send + Sync {
    async fn used(&self, workspace_id: &str, period: &str) -> Result<u64, StoreError>;
    /// Atomic add; returns the count after it. `expires_at`: retention of
    /// the counter (Unix seconds).
    async fn add(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        expires_at: i64,
    ) -> Result<u64, StoreError>;
}

/// Local copy of billing's Entitlements (`entitlements.changed`).
#[async_trait]
pub trait EntitlementsRepository: Send + Sync {
    async fn get(&self, workspace_id: &str) -> Result<Option<Entitlements>, StoreError>;
    /// Keeps the snapshot with the latest `changed_at`.
    async fn record(&self, change: &EntitlementsChanged) -> Result<(), StoreError>;
}

/// Feature flags (catalog `shared_entities::flag_catalog`), effective for a
/// Workspace. Never fails: a read error gives the flag's safe fallback
/// (LLM flags: off).
#[async_trait]
pub trait FeatureFlags: Send + Sync {
    async fn enabled(&self, name: &str, workspace_id: &str) -> bool;
}

/// The caller's Workspace (owned by the `workspace` feature).
#[async_trait]
pub trait WorkspaceLookup: Send + Sync {
    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, StoreError>;
    /// The caller's Workspace and whether they may manage it (owner).
    async fn membership(&self, user_id: &str) -> Result<Option<(String, bool)>, StoreError>;
    /// Workspace Currency (ISO 4217), if the Workspace exists.
    async fn workspace_currency(&self, workspace_id: &str) -> Result<Option<String>, StoreError>;
}

/// AI Lint review jobs per Workspace.
#[async_trait]
pub trait LintReviewRepository: Send + Sync {
    /// `Conflict` when the id exists.
    async fn create(&self, review: &LintReview) -> Result<(), StoreError>;
    async fn get(&self, workspace_id: &str, id: &str) -> Result<Option<LintReview>, StoreError>;
    /// Replaces the stored review only while its status is still `from`
    /// (else `Conflict`), so one transition wins.
    async fn replace(&self, review: &LintReview, from: ReviewStatus) -> Result<(), StoreError>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewerError {
    #[error("the model call timed out")]
    Timeout,
    /// Provider down, refused the request, bad key, ... (never customer content).
    #[error("the model provider failed: {0}")]
    Provider(String),
}

/// The LLM (an OpenAI-compatible provider via Rig, `data`): reviews Lint
/// drafts and drafts appeal texts.
#[async_trait]
pub trait LlmReviewer: Send + Sync {
    /// The model's raw answer (expected: the JSON of `prompt.schema`).
    async fn review(&self, prompt: &ReviewPrompt) -> Result<String, ReviewerError>;
}

/// Runs a started review later, outside the request (async job).
#[async_trait]
pub trait ReviewQueue: Send + Sync {
    async fn enqueue(&self, workspace_id: &str, review_id: &str) -> Result<(), StoreError>;
}

/// Tells billing about AI Lints counted (+1) and given back (-1), so its
/// usage view (`GET /billing`) shows them. `event_id` is stable per change.
#[async_trait]
pub trait AiLintUsageReporter: Send + Sync {
    async fn report(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        event_id: &str,
    ) -> Result<(), StoreError>;
}

/// One page of Templates and the cursor of the next one.
pub type TemplatePage = (Vec<TemplateRecord>, Option<String>);

/// Template state (owner: `templates`), its revisions (snapshots) and the
/// category state Observations, per Workspace.
#[async_trait]
pub trait TemplateStateRepository: Send + Sync {
    async fn get(
        &self,
        workspace_id: &str,
        template_id: &str,
    ) -> Result<Option<TemplateRecord>, StoreError>;

    /// Stores the new revision (snapshot) and the new state, all or
    /// nothing. `Conflict` when that revision exists (another writer won).
    async fn save(&self, workspace_id: &str, detection: &Detection) -> Result<(), StoreError>;

    /// Records the category state Observation `(template_id, category,
    /// correct_category)`, first writer wins. `true` = it was new.
    async fn note_observation(
        &self,
        workspace_id: &str,
        observed: &ObservedTemplate,
        now: i64,
    ) -> Result<bool, StoreError>;

    /// Templates of the Workspace (all, or only flagged ones), by id.
    async fn list(
        &self,
        workspace_id: &str,
        flagged_only: bool,
        cursor: Option<String>,
    ) -> Result<TemplatePage, StoreError>;

    /// Every revision of the Template, newest first.
    async fn history(
        &self,
        workspace_id: &str,
        template_id: &str,
    ) -> Result<Vec<Revision>, StoreError>;

    /// The Template's category state Observations (any order).
    async fn observations(
        &self,
        workspace_id: &str,
        template_id: &str,
    ) -> Result<Vec<ObservationFact>, StoreError>;
}

/// AI appeal texts, one per Reclassification (Template + revision).
#[async_trait]
pub trait AppealDraftRepository: Send + Sync {
    async fn get(
        &self,
        workspace_id: &str,
        template_id: &str,
        revision: u32,
    ) -> Result<Option<AppealDraft>, StoreError>;
    /// `Conflict` when one exists.
    async fn create(&self, draft: &AppealDraft) -> Result<(), StoreError>;
    /// Replaces the stored draft only while its status is still `from`
    /// (else `Conflict`), so one transition wins.
    async fn replace(&self, draft: &AppealDraft, from: ReviewStatus) -> Result<(), StoreError>;
}

/// Runs a started AI appeal text later, outside the request (async job).
#[async_trait]
pub trait AppealDraftQueue: Send + Sync {
    async fn enqueue(
        &self,
        workspace_id: &str,
        template_id: &str,
        revision: u32,
        draft_id: &str,
    ) -> Result<(), StoreError>;
}

/// Announces Reclassifications (`reclassification.detected`, for `alerts`).
#[async_trait]
pub trait ReclassificationPublisher: Send + Sync {
    async fn publish(&self, signal: &ReclassificationDetected) -> Result<(), StoreError>;
}

// ---- Per-template analytics (ticket 38) --------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsGraphError {
    #[error("token rejected by Meta")]
    InvalidToken,
    #[error("no access to the WABA")]
    NoAccess,
    #[error("rate limited by Meta")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("Meta unavailable: {0}")]
    Unavailable(String),
}

/// Read calls of the Graph API for per-template analytics.
#[async_trait]
pub trait TemplateAnalyticsGraph: Send + Sync {
    /// `POST /{waba_id}?is_enabled_for_insights=true`: Meta's permanent opt-in.
    async fn enable_insights(
        &self,
        token: &MetaToken,
        waba_id: &str,
    ) -> Result<(), AnalyticsGraphError>;

    /// `GET /{waba_id}/template_analytics` for at most 10 Template ids.
    async fn template_analytics(
        &self,
        token: &MetaToken,
        waba_id: &str,
        template_ids: &[String],
        start: i64,
        end: i64,
    ) -> Result<Vec<AnalyticsPoint>, AnalyticsGraphError>;
}

/// Connected WABAs with a usable token, for consent and polling.
#[async_trait]
pub trait TemplateAnalyticsTargets: Send + Sync {
    async fn page(
        &self,
        cursor: Option<String>,
    ) -> Result<(Vec<AnalyticsTarget>, Option<String>), StoreError>;
    async fn find(
        &self,
        workspace_id: &str,
        connection_id: &str,
        waba_id: &str,
    ) -> Result<Option<AnalyticsTarget>, StoreError>;
    /// Meta's billing currency of a connected WABA (`connected_waba`
    /// mirror), when known. Cost impact prefers it when a Rate Card has
    /// several currencies.
    async fn waba_currency(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<Option<String>, StoreError>;
}

/// Consent per WABA (who, when; kept forever) with an audit entry.
#[async_trait]
pub trait AnalyticsConsentRepository: Send + Sync {
    async fn get(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<Option<AnalyticsConsent>, StoreError>;
    async fn list(&self, workspace_id: &str) -> Result<Vec<AnalyticsConsent>, StoreError>;
    /// Stores the consent row and its audit entry, all-or-nothing.
    async fn save(&self, consent: &AnalyticsConsent) -> Result<(), StoreError>;
}

/// Daily Template volume, webhook volume, poll watermarks and the Template
/// list per WABA.
#[async_trait]
pub trait TemplateAnalyticsStore: Send + Sync {
    async fn templates_of_waba(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<Vec<String>, StoreError>;
    /// `covered_until` of the WABA's `template_analytics` poll.
    async fn watermark(&self, waba_id: &str) -> Result<Option<i64>, StoreError>;
    async fn set_watermark(&self, waba_id: &str, at: i64) -> Result<(), StoreError>;
    async fn save_analytics_volumes(
        &self,
        workspace_id: &str,
        rows: &[VolumeDay],
    ) -> Result<(), StoreError>;
    async fn analytics_volumes(
        &self,
        workspace_id: &str,
        template_id: &str,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<VolumeDay>, StoreError>;
    async fn webhook_volumes(
        &self,
        workspace_id: &str,
        template_id: &str,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<VolumeDay>, StoreError>;
    /// One atomic attempt to count a delivered message with a Template id
    /// once per `wamid` (seen row + daily +1 in one transaction). The use
    /// case (`record_webhook_volume`) retries [`VolumeAttempt::Conflict`].
    #[allow(clippy::too_many_arguments)]
    async fn try_record_webhook_volume(
        &self,
        workspace_id: &str,
        waba_id: &str,
        template_id: &str,
        wamid: &str,
        date: &str,
        at: i64,
    ) -> Result<VolumeAttempt, StoreError>;
}

/// Outcome of one atomic webhook-volume attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeAttempt {
    /// This attempt counted the message.
    Counted,
    /// The `wamid` was counted before.
    Duplicate,
    /// Another writer moved the daily row; the caller may retry.
    Conflict,
}

/// Rate Cards and FX rates read for cost impact.
#[async_trait]
pub trait CostImpactData: Send + Sync {
    async fn rate_cards(&self) -> Result<Vec<RateCardSnapshot>, StoreError>;
    async fn fx_at_or_before(&self, date: &str) -> Result<Option<FxSnapshot>, StoreError>;
}
