//! `TemplateAnalyticsGraph` over `infra_meta_graph::GraphClient`.

use async_trait::async_trait;
use infra_meta_graph::{Error, GraphClient};

use crate::domain::entities::analytics::{AnalyticsPoint, MetaToken};
use crate::domain::repositories::{AnalyticsGraphError, TemplateAnalyticsGraph};

pub struct GraphTemplateAnalytics {
    graph: GraphClient,
}

impl GraphTemplateAnalytics {
    pub fn new(graph: GraphClient) -> Self {
        Self { graph }
    }
}

fn graph_error(e: Error) -> AnalyticsGraphError {
    match e {
        Error::InvalidToken | Error::InvalidCode => AnalyticsGraphError::InvalidToken,
        Error::NotFound | Error::PermissionDenied { .. } => AnalyticsGraphError::NoAccess,
        Error::RateLimited { retry_after } => AnalyticsGraphError::RateLimited {
            retry_after_secs: retry_after.map(|d| d.as_secs()),
        },
        e @ (Error::Unavailable(_) | Error::Api { .. } | Error::Decode(_)) => {
            AnalyticsGraphError::Unavailable(e.to_string())
        }
    }
}

#[async_trait]
impl TemplateAnalyticsGraph for GraphTemplateAnalytics {
    async fn enable_insights(
        &self,
        token: &MetaToken,
        waba_id: &str,
    ) -> Result<(), AnalyticsGraphError> {
        self.graph
            .enable_template_analytics(token.expose(), waba_id)
            .await
            .map_err(graph_error)
    }

    async fn template_analytics(
        &self,
        token: &MetaToken,
        waba_id: &str,
        template_ids: &[String],
        start: i64,
        end: i64,
    ) -> Result<Vec<AnalyticsPoint>, AnalyticsGraphError> {
        let points = self
            .graph
            .template_analytics(token.expose(), waba_id, template_ids, start, end)
            .await
            .map_err(graph_error)?;
        Ok(points
            .into_iter()
            .map(|p| AnalyticsPoint {
                template_id: p.template_id,
                start: p.start,
                sent: p.sent,
                delivered: p.delivered,
            })
            .collect())
    }
}
