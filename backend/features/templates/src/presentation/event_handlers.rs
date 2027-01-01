//! Non-HTTP entry point of the `templates` Lambda (SNS):
//!
//! - `entitlements.changed` (from billing) -> local Entitlements copy (the
//!   monthly Lint and AI Lint Entitlements).
//! - `lint.review_requested` (from this Lambda) -> run the AI Lint review
//!   job. Idempotent: only a `pending` review runs, once. With the
//!   `ai_lint` flag off it fails without calling the model.
//! - `appeal_pack.draft_requested` (from this Lambda) -> the AI appeal text
//!   job. Idempotent like the review job; with `appeal_pack_ai_text` off it
//!   fails without calling the model.
//! - `observation.template_state` (from ingest) -> Template state,
//!   revision, Reclassification signals (`record_template_state`).
//! - `observation.template_category_update` (ingest, webhooks) -> the same
//!   path: webhook and poll readings of one fact give one revision and one
//!   signal.
//! - `observation.message_status` with a Template id -> webhook volume for
//!   cost impact without the template analytics opt-in (ticket 38).
//!   All ignored while `template_monitoring` is off for the Workspace.

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::appeal_pack::{self, AppealDraftRequested};
use shared_entities::cost_impact::utc_date;
use shared_entities::entitlements::{self, EntitlementsChanged};
use shared_entities::flag_catalog::{AI_LINT, APPEAL_PACK_AI_TEXT, TEMPLATE_MONITORING};
use shared_entities::observation::{
    self, MessageStatus, MessageStatusKind, TemplateCategoryUpdate, TemplateState,
};

use crate::domain::entities::template_state::{ObservedTemplate, valid_template_id};
use crate::domain::usecases::record_template_state::record_template_state;
use crate::domain::usecases::record_webhook_volume::record_webhook_volume;
use shared_entities::lint::{self, LintReviewRequested};

use crate::domain::usecases::ai_review::run_ai_review;
use crate::domain::usecases::appeal_draft::run_draft;
use crate::presentation::lambda_handler::AppState;

pub struct OnTemplatesEvent {
    pub state: AppState,
}

#[async_trait]
impl EventHandler for OnTemplatesEvent {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == entitlements::event_types::ENTITLEMENTS_CHANGED
            && e.version == entitlements::VERSION
        {
            let change: EntitlementsChanged = e.decode()?;
            self.state.entitlements.record(&change).await?;
        } else if e.event_type == lint::event_types::LINT_REVIEW_REQUESTED
            && e.version == lint::VERSION
        {
            let job: LintReviewRequested = e.decode()?;
            let now = self.state.clock.now();
            let mut deps = self.state.ai_deps();
            // Switched off since it was queued: fail it without calling the
            // model (the AI Lint is given back).
            if !self.state.flags.enabled(AI_LINT, &job.workspace_id).await {
                deps.reviewer = None;
            }
            run_ai_review(&deps, &job.workspace_id, &job.review_id, now).await?;
        } else if e.event_type == appeal_pack::event_types::APPEAL_DRAFT_REQUESTED
            && e.version == appeal_pack::VERSION
        {
            let job: AppealDraftRequested = e.decode()?;
            let now = self.state.clock.now();
            let mut deps = self.state.draft_deps();
            // Switched off since it was queued: fail it without calling the
            // model (the count is given back).
            if !self
                .state
                .flags
                .enabled(APPEAL_PACK_AI_TEXT, &job.workspace_id)
                .await
            {
                deps.reviewer = None;
            }
            run_draft(
                &deps,
                &job.workspace_id,
                &job.template_id,
                job.revision,
                &job.draft_id,
                now,
            )
            .await?;
        } else if (e.event_type == observation::event_types::TEMPLATE_STATE
            || e.event_type == observation::event_types::TEMPLATE_CATEGORY_UPDATE)
            && e.version == observation::VERSION
        {
            let Some(ws) = e.workspace_id.clone() else {
                tracing::warn!("template reading without Workspace ignored");
                return Ok(());
            };
            if !self.state.flags.enabled(TEMPLATE_MONITORING, &ws).await {
                return Ok(());
            }
            let observed = if e.event_type == observation::event_types::TEMPLATE_STATE {
                ObservedTemplate::from_state(e.decode::<TemplateState>()?)
            } else {
                ObservedTemplate::from_category_update(e.decode::<TemplateCategoryUpdate>()?)
            };
            record_template_state(
                self.state.states.as_ref(),
                self.state.reclassifications.as_ref(),
                &self.state.cost_deps(),
                &ws,
                &observed,
                self.state.clock.now(),
            )
            .await?;
        } else if e.event_type == observation::event_types::MESSAGE_STATUS
            && e.version == observation::VERSION
        {
            let Some(ws) = e.workspace_id.clone() else {
                return Ok(());
            };
            if !self.state.flags.enabled(TEMPLATE_MONITORING, &ws).await {
                return Ok(());
            }
            let s: MessageStatus = e.decode()?;
            if s.status != MessageStatusKind::Delivered {
                return Ok(());
            }
            let Some(template_id) = s.template_id.as_deref() else {
                return Ok(());
            };
            // The id becomes a sort key: anything but a Meta Template id
            // (ASCII digits, 1-32) is skipped, never written.
            if !valid_template_id(template_id) {
                tracing::debug!(
                    len = template_id.len(),
                    "message status with an invalid Template id ignored"
                );
                return Ok(());
            }
            let date = utc_date(s.timestamp);
            record_webhook_volume(
                self.state.analytics_store.as_ref(),
                &ws,
                &s.waba_id,
                template_id,
                &s.wamid,
                &date,
                self.state.clock.now(),
            )
            .await?;
        }
        Ok(())
    }
}
