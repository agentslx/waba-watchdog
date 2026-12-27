//! Non-HTTP entry point of the `templates` Lambda (SNS):
//!
//! - `entitlements.changed` (from billing) -> local Entitlements copy (the
//!   monthly Lint and AI Lint Entitlements).
//! - `lint.review_requested` (from this Lambda) -> run the AI Lint review
//!   job. Idempotent: only a `pending` review runs, once. With the
//!   `ai_lint` flag off it fails without calling the model.
//! - `observation.template_state` (from ingest) -> Template state,
//!   revision, Reclassification signals (`record_template_state`).
//!   Ignored while `template_monitoring` is off for the Workspace.

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::entitlements::{self, EntitlementsChanged};
use shared_entities::flag_catalog::{AI_LINT, TEMPLATE_MONITORING};
use shared_entities::observation::{self, TemplateState};

use crate::domain::entities::template_state::ObservedTemplate;
use crate::domain::usecases::record_template_state::record_template_state;
use shared_entities::lint::{self, LintReviewRequested};

use crate::domain::usecases::ai_review::run_ai_review;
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
        } else if e.event_type == observation::event_types::TEMPLATE_STATE
            && e.version == observation::VERSION
        {
            let Some(ws) = e.workspace_id.clone() else {
                tracing::warn!("template state without Workspace ignored");
                return Ok(());
            };
            if !self.state.flags.enabled(TEMPLATE_MONITORING, &ws).await {
                return Ok(());
            }
            let s: TemplateState = e.decode()?;
            let observed = ObservedTemplate {
                name: s
                    .template
                    .name
                    .clone()
                    .unwrap_or_else(|| s.template.template_id.clone()),
                waba_id: s.template.waba_id,
                template_id: s.template.template_id,
                language: s.template.language,
                status: s.status,
                category: s.category,
                correct_category: s.correct_category,
                previous_category: s.previous_category,
                applies_at: None,
                components: s.components,
                content_sha256: s.content_sha256,
                observed_at: s.observed_at,
            };
            record_template_state(
                self.state.states.as_ref(),
                self.state.reclassifications.as_ref(),
                &ws,
                &observed,
                self.state.clock.now(),
            )
            .await?;
        }
        Ok(())
    }
}
