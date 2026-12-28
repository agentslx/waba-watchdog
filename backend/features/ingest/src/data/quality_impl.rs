//! Quality Rating state on the Phone Number row (`waba_phone_number`,
//! ticket 27) and the `phone_quality.changed` publisher.

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Db, Error as DbError, Key, Version};
use infra_event_bus::{Envelope, EventBus};
use shared_entities::phone_quality::{self, PhoneQualityChanged, QualityRating};

use crate::data::datasources::db_datasource::WabaPhoneNumberRow;
use crate::data::repository_impl::repo_err;
use crate::domain::entities::connection::PhoneNumber;
use crate::domain::entities::phone_quality::QualityState;
use crate::domain::repositories::{
    PhoneQualityStore, PublishError, QualitySignals, RepositoryError, RowVersion, StoredQuality,
};

#[derive(Clone)]
pub struct DbPhoneQuality {
    db: Db,
}

impl DbPhoneQuality {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

fn state_of(row: &WabaPhoneNumberRow) -> QualityState {
    QualityState {
        rating: row.quality_rating.clone(),
        // Rows before ticket 27 (and never-assessed rows): the rating
        // connect stored is the last known one.
        known: row
            .quality_known
            .as_deref()
            .or(row.quality_rating.as_deref())
            .and_then(QualityRating::parse),
        revision: row.quality_revision,
    }
}

#[async_trait]
impl PhoneQualityStore for DbPhoneQuality {
    async fn load(&self, waba_id: &str, phone_id: &str) -> Result<StoredQuality, RepositoryError> {
        let row = self
            .db
            .table::<WabaPhoneNumberRow>()
            .get_versioned(&Key::new(waba_id, phone_id))
            .await
            .map_err(repo_err)?;
        Ok(match row {
            Some(v) => StoredQuality {
                state: state_of(&v.item),
                version: Some(RowVersion(Arc::new(v.version))),
            },
            None => StoredQuality::default(),
        })
    }

    async fn save(
        &self,
        waba_id: &str,
        reading: &PhoneNumber,
        next: Option<&QualityState>,
        at: i64,
        expected: &StoredQuality,
    ) -> Result<bool, RepositoryError> {
        let table = self.db.table::<WabaPhoneNumberRow>();
        let key = Key::new(waba_id, &reading.phone_number_id);
        let current = table.get(&key).await.map_err(repo_err)?;
        let mut row = current.unwrap_or_else(|| WabaPhoneNumberRow {
            waba_id: waba_id.to_owned(),
            phone_number_id: reading.phone_number_id.clone(),
            display_phone_number: None,
            verified_name: None,
            quality_rating: None,
            discovered_at: at,
            quality_known: None,
            quality_revision: 0,
            quality_checked_at: None,
            quality_changed_at: None,
        });
        if reading.display_phone_number.is_some() {
            row.display_phone_number = reading.display_phone_number.clone();
        }
        if reading.verified_name.is_some() {
            row.verified_name = reading.verified_name.clone();
        }
        row.quality_checked_at = Some(at);
        if let Some(next) = next {
            let differs = row.quality_rating != next.rating;
            if differs {
                row.quality_changed_at = Some(at);
            } else if row.quality_revision == 0 {
                // First assessment, same as at connect: known since then.
                row.quality_changed_at = Some(row.discovered_at.min(at));
            }
            row.quality_rating = next.rating.clone();
            row.quality_known = next.known.map(|k| k.as_str().to_owned());
            row.quality_revision = next.revision;
        }
        let result = match &expected.version {
            Some(v) => {
                let version =
                    v.0.downcast_ref::<Version>()
                        .ok_or_else(|| RepositoryError("foreign row version".into()))?;
                table.put_if_version(&row, version).await.map(|_| ())
            }
            None => table.put_if_absent(&row).await.map(|_| ()),
        };
        match result {
            Ok(()) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(repo_err(e)),
        }
    }
}

pub struct BusQualitySignals {
    bus: Arc<dyn EventBus>,
}

impl BusQualitySignals {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

#[async_trait]
impl QualitySignals for BusQualitySignals {
    async fn publish(&self, s: &PhoneQualityChanged) -> Result<(), PublishError> {
        let envelope = Envelope::new(
            phone_quality::event_types::PHONE_QUALITY_CHANGED,
            phone_quality::VERSION,
            s.detected_at,
            s,
        )
        .map_err(|e| PublishError(e.to_string()))?
        .with_id(s.event_id())
        .workspace(&s.workspace_id);
        self.bus
            .publish(&envelope)
            .await
            .map_err(|e| PublishError(e.to_string()))
    }
}
