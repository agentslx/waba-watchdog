//! Scheduled jobs of the `spend` Lambda (EventBridge Scheduler,
//! `{"schedule": "<job>"}`):
//!
//! - `poll-pricing-analytics` (every 30 min): Polling-only WABAs are read
//!   every run; push-mode WABAs reconcile completed UTC days once a day.
//!   Watermark-aware (covered windows are skipped). A Meta or storage
//!   failure for one WABA is logged and retried next run without stopping
//!   the others; a target-listing failure fails the invocation.

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::SharedClock;
use infra_event_bus::HandlerError;
use infra_runtime::{ScheduleEvent, ScheduleHandler};

use crate::domain::entities::rate_card::RateCardBook;
use crate::domain::repositories::{
    BudgetRepository, BudgetSignalPublisher, BudgetThresholds, FxRateRepository,
    PricingAnalyticsGraph, PricingStore, PricingTargets, RateCardRepository, SpendStore,
    WorkspaceInfo,
};
use crate::domain::usecases::budgets::BudgetDeps;
use crate::domain::usecases::poll_pricing::{POLL_PRICING_JOB, PricingPorts, poll_pricing};
use crate::domain::usecases::rate_cards::load_book;

pub struct Jobs {
    pub targets: Arc<dyn PricingTargets>,
    pub graph: Arc<dyn PricingAnalyticsGraph>,
    pub store: Arc<dyn PricingStore>,
    pub workspaces: Arc<dyn WorkspaceInfo>,
    pub rate_cards: Arc<dyn RateCardRepository>,
    pub clock: SharedClock,
    /// Budget evaluation after polling writes (ticket 32).
    pub budgets: Arc<dyn BudgetRepository>,
    pub fx: Arc<dyn FxRateRepository>,
    pub spend: Arc<dyn SpendStore>,
    pub budget_thresholds: Arc<dyn BudgetThresholds>,
    pub budget_signals: Arc<dyn BudgetSignalPublisher>,
}

impl Jobs {
    fn ports<'a>(
        &'a self,
        book: &'a RateCardBook,
        budgets: &'a BudgetDeps<'a>,
    ) -> PricingPorts<'a> {
        PricingPorts {
            targets: self.targets.as_ref(),
            graph: self.graph.as_ref(),
            store: self.store.as_ref(),
            workspaces: self.workspaces.as_ref(),
            book,
            budgets: Some(budgets),
        }
    }
}

#[async_trait]
impl ScheduleHandler for Jobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        if event.name != POLL_PRICING_JOB {
            tracing::warn!(job = %event.name, "unknown scheduled job ignored");
            return Ok(());
        }
        let now = self.clock.now();
        let book = load_book(self.rate_cards.as_ref()).await?;
        let budgets = BudgetDeps {
            budgets: self.budgets.as_ref(),
            spend: self.spend.as_ref(),
            fx: self.fx.as_ref(),
            thresholds: self.budget_thresholds.as_ref(),
            workspaces: self.workspaces.as_ref(),
            signals: self.budget_signals.as_ref(),
        };
        match poll_pricing(&self.ports(&book, &budgets), now).await {
            Ok(r) => {
                tracing::info!(
                    polled = r.polled,
                    covered = r.covered,
                    failed = r.failed,
                    "pricing_analytics poll run"
                );
                Ok(())
            }
            Err(e) => {
                tracing::error!(error = %e, "pricing_analytics poll failed");
                Err(e.into())
            }
        }
    }
}
