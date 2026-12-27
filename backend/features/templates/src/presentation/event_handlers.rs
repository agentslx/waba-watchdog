//! Non-HTTP entry point of the `templates` Lambda (SNS):
//!
//! - `entitlements.changed` (from billing) -> local Entitlements copy (the
//!   monthly Lint and AI Lint Entitlements).
//! - `lint.review_requested` (from this Lambda) -> run the AI Lint review
//!   job. Idempotent: only a `pending` review runs, once.

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::entitlements::{self, EntitlementsChanged};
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
            run_ai_review(
                &self.state.ai_deps(),
                &job.workspace_id,
                &job.review_id,
                now,
            )
            .await?;
        }
        Ok(())
    }
}
