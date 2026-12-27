//! Port towards `billing`: the countries of a Workspace's monitored Phone
//! Numbers (`regional_band.countries` on the event bus).

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventBus};
use shared_entities::regional_band::{BandCountries, VERSION, event_types};
use sha2::{Digest, Sha256};

use crate::domain::repositories::{BandCountryReports, PublishError};

pub struct BusBandCountryReports {
    bus: Arc<dyn EventBus>,
}

impl BusBandCountryReports {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

#[async_trait]
impl BandCountryReports for BusBandCountryReports {
    async fn report(&self, countries: &BandCountries) -> Result<(), PublishError> {
        // Stable per snapshot: a retry of the same report is one event.
        let digest = Sha256::digest(
            serde_json::to_vec(countries).map_err(|e| PublishError(e.to_string()))?,
        );
        let envelope = Envelope::new(
            event_types::BAND_COUNTRIES,
            VERSION,
            countries.as_of,
            countries,
        )
        .map_err(|e| PublishError(e.to_string()))?
        .with_id(format!(
            "{}:{}:{}:{}",
            event_types::BAND_COUNTRIES,
            countries.workspace_id,
            countries.as_of,
            hex::encode(&digest[..8])
        ))
        .workspace(&countries.workspace_id);
        self.bus
            .publish(&envelope)
            .await
            .map_err(|e| PublishError(e.to_string()))
    }
}
