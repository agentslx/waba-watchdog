use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use infra_cipher::{Aad, Cipher};
use infra_db::{Db, Key, Transaction};
use uuid::Uuid;

use crate::data::datasources::db_datasource::{
    MetaAppConnectionRow, WebhookDedupeRow, WebhookPayloadRow,
};
use crate::domain::entities::meta_app_connection::{MetaAppConnection, hash_verify_token};
use crate::domain::entities::raw_payload::{
    DEDUPE_RETENTION_SECS, RAW_PAYLOAD_RETENTION_SECS, RawPayload, StoreOutcome,
};
use crate::domain::repositories::{ConnectionRepository, PayloadRepository, RepositoryError};

const APP_SECRET_FIELD: &str = "app_secret";
const SYSTEM_USER_TOKEN_FIELD: &str = "system_user_token";

fn aad(workspace_id: &str, connection_id: &str, field: &str) -> Aad {
    Aad::new(&[workspace_id, connection_id, field])
}

fn repo_err(err: impl std::fmt::Display) -> RepositoryError {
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
#[derive(Clone)]
pub struct DbConnectionRepository {
    db: Db,
    cipher: Arc<dyn Cipher>,
}

impl DbConnectionRepository {
    pub fn new(db: Db, cipher: Arc<dyn Cipher>) -> Self {
        Self { db, cipher }
    }

    /// Creates a connection with a fresh id and a fresh random verify token
    /// (two v4 UUIDs = 244 bits from the OS RNG).
    pub async fn create(&self, new: NewConnection) -> Result<CreatedConnection, RepositoryError> {
        let connection_id = Uuid::new_v4().to_string();
        let verify_token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let seal = |field: &str, value: &str| {
            self.cipher
                .seal(
                    value.as_bytes(),
                    &aad(&new.workspace_id, &connection_id, field),
                )
                .map_err(repo_err)
        };
        let row = MetaAppConnectionRow {
            app_secret: seal(APP_SECRET_FIELD, &new.app_secret)?,
            system_user_token: new
                .system_user_token
                .as_deref()
                .map(|token| seal(SYSTEM_USER_TOKEN_FIELD, token))
                .transpose()?,
            verify_token_sha256: hash_verify_token(&verify_token),
            created_at: now(),
            connection_id: connection_id.clone(),
            workspace_id: new.workspace_id,
            app_id: new.app_id,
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
            .get(&Key::single(connection_id))
            .await
            .map_err(repo_err)?
        else {
            return Ok(None);
        };
        let app_secret = self
            .cipher
            .open(
                &row.app_secret,
                &aad(&row.workspace_id, &row.connection_id, APP_SECRET_FIELD),
            )
            .map_err(repo_err)?;
        Ok(Some(MetaAppConnection {
            app_secret: String::from_utf8(app_secret).map_err(repo_err)?,
            connection_id: row.connection_id,
            workspace_id: row.workspace_id,
            verify_token_sha256: row.verify_token_sha256,
        }))
    }
}

/// Raw payloads + dedupe keys, written in one transaction: the dedupe key
/// with put-if-absent (first writer wins), the payload with it.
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
    async fn store_once(&self, payload: RawPayload) -> Result<StoreOutcome, RepositoryError> {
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
            Ok(()) => Ok(StoreOutcome::Stored),
            Err(infra_db::Error::ConditionFailed) => Ok(StoreOutcome::Duplicate),
            Err(err) => Err(repo_err(err)),
        }
    }
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}
