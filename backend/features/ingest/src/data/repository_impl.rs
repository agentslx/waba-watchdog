use std::sync::Arc;

use async_trait::async_trait;
use infra_cipher::{Aad, Cipher};
use infra_clock::SharedClock;
use infra_db::{Db, Key, Transaction};
use infra_event_bus::{Envelope, EventBus};
use sha2::{Digest, Sha256};
use shared_entities::observation::{self, Observation};
use uuid::Uuid;

use crate::data::datasources::db_datasource::{
    MetaAppConnectionRow, ObservationDedupeRow, WabaClaimRow, WebhookDedupeRow, WebhookPayloadRow,
    connection_key,
};
use crate::domain::entities::connection::{DataMode, token_hint};
use crate::domain::entities::meta_app_connection::{MetaAppConnection, hash_verify_token};
use crate::domain::entities::observation_scope::{
    OBSERVATION_DEDUPE_RETENTION_SECS, ObservationScope,
};
use crate::domain::entities::raw_payload::{
    DEDUPE_RETENTION_SECS, RAW_PAYLOAD_RETENTION_SECS, RawPayload,
};
use crate::domain::repositories::{
    ConnectionRepository, ObservationPublisher, ObservationRepository, PayloadRepository,
    PublishError, RepositoryError, RoutedConnection,
};

pub(crate) const APP_SECRET_FIELD: &str = "app_secret";

/// A fresh random verify token: two v4 UUIDs (244 bits from the OS RNG),
/// 64 hex characters.
pub(crate) fn new_verify_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
pub(crate) const SYSTEM_USER_TOKEN_FIELD: &str = "system_user_token";

pub(crate) fn aad(workspace_id: &str, connection_id: &str, field: &str) -> Aad {
    Aad::new(&[workspace_id, connection_id, field])
}

pub(crate) fn repo_err(err: impl std::fmt::Display) -> RepositoryError {
    RepositoryError(err.to_string())
}

/// Input to create a Meta App Connection (dev seed now; `workspace` later).
pub struct NewConnection {
    pub workspace_id: String,
    pub app_id: String,
    pub app_secret: String,
    pub system_user_token: Option<String>,
}

/// Returned once on creation. `verify_token` is never stored in plain text.
pub struct CreatedConnection {
    pub connection_id: String,
    pub verify_token: String,
}

/// Meta App Connections in the db, secrets sealed with the cipher.
/// Management (Polling connect, rotate, remove): `connections_impl.rs`.
#[derive(Clone)]
pub struct DbConnectionRepository {
    pub(crate) db: Db,
    pub(crate) cipher: Arc<dyn Cipher>,
    pub(crate) clock: SharedClock,
}

impl DbConnectionRepository {
    pub fn new(db: Db, cipher: Arc<dyn Cipher>, clock: SharedClock) -> Self {
        Self { db, cipher, clock }
    }

    /// Creates a connection with a fresh id and a fresh random verify token
    /// (two v4 UUIDs = 244 bits from the OS RNG).
    pub async fn create(&self, new: NewConnection) -> Result<CreatedConnection, RepositoryError> {
        let connection_id = Uuid::new_v4().to_string();
        let verify_token = new_verify_token();
        let seal = |field: &str, value: &str| {
            self.cipher
                .seal(
                    value.as_bytes(),
                    &aad(&new.workspace_id, &connection_id, field),
                )
                .map_err(repo_err)
        };
        let row = MetaAppConnectionRow {
            data_mode: DataMode::Webhook.as_str().to_owned(),
            app_secret: Some(seal(APP_SECRET_FIELD, &new.app_secret)?),
            system_user_token: new
                .system_user_token
                .as_deref()
                .map(|token| seal(SYSTEM_USER_TOKEN_FIELD, token))
                .transpose()?,
            token_hint: new.system_user_token.as_deref().map(token_hint),
            verify_token_sha256: Some(hash_verify_token(&verify_token)),
            created_at: self.clock.now(),
            token_updated_at: None,
            webhook_configured_at: None,
            connection_id: connection_id.clone(),
            workspace_id: new.workspace_id,
            app_id: Some(new.app_id),
        };
        self.db
            .table::<MetaAppConnectionRow>()
            .put_if_absent(&row)
            .await
            .map_err(repo_err)?;
        Ok(CreatedConnection {
            connection_id,
            verify_token,
        })
    }
}

#[async_trait]
impl ConnectionRepository for DbConnectionRepository {
    async fn find(
        &self,
        connection_id: &str,
    ) -> Result<Option<MetaAppConnection>, RepositoryError> {
        let Some(row) = self
            .db
            .table::<MetaAppConnectionRow>()
            .get(&connection_key(connection_id))
            .await
            .map_err(repo_err)?
        else {
            return Ok(None);
        };
        // Polling connections have no webhook (no App Secret, no verify token).
        let (Some(sealed_secret), Some(verify_token_sha256)) =
            (&row.app_secret, &row.verify_token_sha256)
        else {
            return Ok(None);
        };
        let app_secret = self
            .cipher
            .open(
                sealed_secret,
                &aad(&row.workspace_id, &row.connection_id, APP_SECRET_FIELD),
            )
            .map_err(repo_err)?;
        Ok(Some(MetaAppConnection {
            app_secret: String::from_utf8(app_secret).map_err(repo_err)?,
            connection_id: row.connection_id,
            workspace_id: row.workspace_id,
            verify_token_sha256: verify_token_sha256.clone(),
        }))
    }

    async fn tech_provider_route(
        &self,
        waba_id: &str,
    ) -> Result<Option<RoutedConnection>, RepositoryError> {
        let Some(claim) = self
            .db
            .table::<WabaClaimRow>()
            .get(&WabaClaimRow::key_of(waba_id))
            .await
            .map_err(repo_err)?
        else {
            return Ok(None);
        };
        let row = self
            .db
            .table::<MetaAppConnectionRow>()
            .get(&connection_key(&claim.connection_id))
            .await
            .map_err(repo_err)?;
        Ok(row
            .filter(|r| r.data_mode == DataMode::TechProvider.as_str())
            .map(|r| RoutedConnection {
                connection_id: r.connection_id,
                workspace_id: r.workspace_id,
            }))
    }
}

/// Raw payloads + dedupe keys, written in one transaction after publishing:
/// the dedupe key with put-if-absent (first mark wins), the payload with it.
#[derive(Clone)]
pub struct DbPayloadRepository {
    db: Db,
}

impl DbPayloadRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl PayloadRepository for DbPayloadRepository {
    async fn is_processed(
        &self,
        connection_id: &str,
        sha256: &str,
    ) -> Result<bool, RepositoryError> {
        Ok(self
            .db
            .table::<WebhookDedupeRow>()
            .get(&Key::new(connection_id, sha256))
            .await
            .map_err(repo_err)?
            .is_some())
    }

    async fn mark_processed(&self, payload: RawPayload) -> Result<(), RepositoryError> {
        let dedupe = WebhookDedupeRow {
            connection_id: payload.connection_id.clone(),
            sha256: payload.sha256.clone(),
            received_at: payload.received_at,
            expires_at: payload.received_at + DEDUPE_RETENTION_SECS,
        };
        let row = WebhookPayloadRow {
            expires_at: payload.received_at + RAW_PAYLOAD_RETENTION_SECS,
            connection_id: payload.connection_id,
            workspace_id: payload.workspace_id,
            sha256: payload.sha256,
            body: payload.body,
            received_at: payload.received_at,
        };
        match self
            .db
            .transact(Transaction::new().put_if_absent(&dedupe).put(&row))
            .await
        {
            // A concurrent delivery of the same body was marked first.
            Ok(()) | Err(infra_db::Error::ConditionFailed) => Ok(()),
            Err(err) => Err(repo_err(err)),
        }
    }
}

/// Observation natural keys in the db (`observation_dedupe`).
#[derive(Clone)]
pub struct DbObservationRepository {
    db: Db,
}

impl DbObservationRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl ObservationRepository for DbObservationRepository {
    async fn is_published(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<bool, RepositoryError> {
        Ok(self
            .db
            .table::<ObservationDedupeRow>()
            .get(&Key::new(&scope.workspace_id, observation.natural_key()))
            .await
            .map_err(repo_err)?
            .is_some())
    }

    async fn mark_published(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<(), RepositoryError> {
        let row = ObservationDedupeRow {
            workspace_id: scope.workspace_id.clone(),
            natural_key: observation.natural_key(),
            event_type: observation.event_type().to_owned(),
            connection_id: scope.connection_id.clone(),
            occurred_at: observation.occurred_at(),
            received_at: scope.received_at,
            expires_at: scope.received_at + OBSERVATION_DEDUPE_RETENTION_SECS,
        };
        match self
            .db
            .table::<ObservationDedupeRow>()
            .put_if_absent(&row)
            .await
        {
            // First mark wins (keeps the first `received_at`).
            Ok(_) | Err(infra_db::Error::ConditionFailed) => Ok(()),
            Err(err) => Err(repo_err(err)),
        }
    }
}

/// Observations as event-bus envelopes: `type` = event type, `payload` =
/// the inner shared struct, id = sha256(workspace_id | natural key) so
/// redeliveries and re-observations of one fact share an id.
#[derive(Clone)]
pub struct BusObservationPublisher {
    bus: Arc<dyn EventBus>,
}

impl BusObservationPublisher {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

fn envelope(
    scope: &ObservationScope,
    observation: &Observation,
) -> Result<Envelope, infra_event_bus::Error> {
    let (event_type, version, at) = (
        observation.event_type(),
        observation::VERSION,
        observation.occurred_at(),
    );
    let envelope = match observation {
        Observation::MessageStatus(o) => Envelope::new(event_type, version, at, o),
        Observation::TemplateCategoryUpdate(o) => Envelope::new(event_type, version, at, o),
        Observation::PhoneQualityUpdate(o) => Envelope::new(event_type, version, at, o),
        Observation::TemplateQualityUpdate(o) => Envelope::new(event_type, version, at, o),
        Observation::TemplateState(o) => Envelope::new(event_type, version, at, o),
    }?;
    let id = hex::encode(Sha256::digest(format!(
        "{}|{}",
        scope.workspace_id,
        observation.natural_key()
    )));
    Ok(envelope
        .with_id(id)
        .workspace(&scope.workspace_id)
        .connection(&scope.connection_id))
}

#[async_trait]
impl ObservationPublisher for BusObservationPublisher {
    async fn publish(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<(), PublishError> {
        let envelope = envelope(scope, observation).map_err(|e| PublishError(e.to_string()))?;
        self.bus
            .publish(&envelope)
            .await
            .map_err(|e| PublishError(e.to_string()))
    }
}
