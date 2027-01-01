//! `PricingAnalyticsGraph` over `infra_meta_graph::GraphClient`.

use async_trait::async_trait;
use infra_meta_graph::{Error, GraphClient};

use crate::domain::entities::meta_spend::MetaToken;
use crate::domain::repositories::{AnalyticsGraphError, AnalyticsPoint, PricingAnalyticsGraph};

pub struct GraphPricing {
    graph: GraphClient,
}

impl GraphPricing {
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
impl PricingAnalyticsGraph for GraphPricing {
    async fn pricing_analytics(
        &self,
        token: &MetaToken,
        waba_id: &str,
        start: i64,
        end: i64,
    ) -> Result<Vec<AnalyticsPoint>, AnalyticsGraphError> {
        let points = self
            .graph
            .pricing_analytics(token.expose(), waba_id, start, end)
            .await
            .map_err(graph_error)?;
        Ok(points
            .into_iter()
            .map(|p| AnalyticsPoint {
                start: p.start,
                country: p.country,
                pricing_type: p.pricing_type,
                pricing_category: p.pricing_category,
                volume: p.volume,
                cost_micros: p.cost_micros,
            })
            .collect())
    }
}
