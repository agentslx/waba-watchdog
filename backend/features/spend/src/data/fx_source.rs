//! `FxRateSource` adapter over the `infra-fx` module (Frankfurter in
//! production, `FakeFx` in tests).

use std::sync::Arc;

use async_trait::async_trait;
use infra_fx::FxRates;

use crate::domain::entities::fx::FxRate;
use crate::domain::repositories::{FxRateSource, RepoError};

pub struct FxModuleSource {
    source: Arc<dyn FxRates>,
}

impl FxModuleSource {
    pub fn new(source: Arc<dyn FxRates>) -> Self {
        Self { source }
    }
}

#[async_trait]
impl FxRateSource for FxModuleSource {
    async fn daily(&self, date: &str) -> Result<FxRate, RepoError> {
        let fetched = self
            .source
            .daily(date)
            .await
            .map_err(|e| RepoError::Unavailable(format!("fx source: {e}")))?;
        Ok(FxRate {
            date: fetched.date,
            rates: fetched.rates,
        })
    }
}
