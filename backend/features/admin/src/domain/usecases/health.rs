//! System health view: counters per UTC day from every domain.

use crate::domain::entities::ops::HealthReport;
use crate::domain::repositories::{HealthRepository, OpsError};

pub async fn system_health(
    health: &dyn HealthRepository,
    days: usize,
) -> Result<HealthReport, OpsError> {
    let days = health.days(days).await?;
    let mut counters = health.known_counters();
    let mut others: Vec<String> = days
        .iter()
        .flat_map(|d| d.counts.keys())
        .filter(|c| !counters.contains(c))
        .cloned()
        .collect();
    others.sort();
    others.dedup();
    counters.extend(others);
    Ok(HealthReport {
        days,
        counters,
        not_connected: health.not_connected(),
    })
}
