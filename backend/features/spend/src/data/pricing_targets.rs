//! `PricingTargets` over the connected-WABA tables (`connected_waba`,
//! `meta_app_connection`). Reads the same row shapes ingest writes; the
//! system user token is opened with the same AAD as ingest.

use std::sync::Arc;

use async_trait::async_trait;
use infra_cipher::{Aad, Cipher, Sealed};
use infra_db::{Cursor, Db, Entity, Index, Key, Query};
use serde::{Deserialize, Serialize};

use crate::domain::entities::meta_spend::{MetaToken, SourceMode};
use crate::domain::repositories::{PricingTarget, PricingTargets, RepoError};

/// Declared index of ingest's `connected_waba` table: every WABA, one
/// partition sorted by WABA id.
pub const ALL_WABAS: Index = Index::new("all_wabas");
pub const ALL_WABAS_PARTITION: &str = "all";
const PAGE_SIZE: usize = 50;
const SYSTEM_USER_TOKEN_FIELD: &str = "system_user_token";

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

fn default_mode() -> String {
    "webhook".to_owned()
}

/// The connection fields pricing polling needs (mirrors ingest's row).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaAppConnectionRow {
    pub connection_id: String,
    pub workspace_id: String,
    #[serde(default = "default_mode")]
    pub data_mode: String,
    #[serde(default)]
    pub system_user_token: Option<Sealed>,
}

impl Entity for MetaAppConnectionRow {
    const TABLE: &'static str = "meta_app_connection";

    fn key(&self) -> Key {
        Key::single(&self.connection_id)
    }
}

/// One connected WABA (mirrors ingest's row; extra ingest fields are
/// ignored on read).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedWabaRow {
    pub connection_id: String,
    pub waba_id: String,
    pub workspace_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
}

impl Entity for ConnectedWabaRow {
    const TABLE: &'static str = "connected_waba";
    const INDEXES: &'static [Index] = &[ALL_WABAS];

    fn key(&self) -> Key {
        Key::new(&self.connection_id, &self.waba_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == ALL_WABAS).then(|| Key::new(ALL_WABAS_PARTITION, &self.waba_id))
    }
}

#[derive(Clone)]
pub struct DbPricingTargets {
    db: Db,
    cipher: Arc<dyn Cipher>,
}

impl DbPricingTargets {
    pub fn new(db: Db, cipher: Arc<dyn Cipher>) -> Self {
        Self { db, cipher }
    }

    async fn target_of(&self, waba: ConnectedWabaRow) -> Result<Option<PricingTarget>, RepoError> {
        let Some(row) = self
            .db
            .table::<MetaAppConnectionRow>()
            .get(&Key::single(&waba.connection_id))
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        let Some(sealed) = &row.system_user_token else {
            return Ok(None);
        };
        let aad = Aad::new(&[
            &row.workspace_id,
            &row.connection_id,
            SYSTEM_USER_TOKEN_FIELD,
        ]);
        let token = match self.cipher.open(sealed, &aad) {
            Ok(plain) => String::from_utf8(plain)
                .ok()
                .and_then(|t| MetaToken::parse(&t)),
            Err(_) => None,
        };
        let Some(token) = token else {
            tracing::error!(connection_id = %row.connection_id, "stored token unreadable, WABA not polled");
            return Ok(None);
        };
        let mode = match SourceMode::parse(&row.data_mode) {
            Some(mode) => mode,
            None => {
                tracing::warn!(
                    connection_id = %row.connection_id,
                    data_mode = %row.data_mode,
                    "unknown data mode, treating connection as webhook"
                );
                SourceMode::Webhook
            }
        };
        Ok(Some(PricingTarget {
            mode,
            workspace_id: row.workspace_id,
            connection_id: row.connection_id,
            waba_id: waba.waba_id,
            currency: waba.currency,
            token,
        }))
    }
}

#[async_trait]
impl PricingTargets for DbPricingTargets {
    async fn page(
        &self,
        cursor: Option<String>,
    ) -> Result<(Vec<PricingTarget>, Option<String>), RepoError> {
        let mut query = Query::index(ALL_WABAS, ALL_WABAS_PARTITION).limit(PAGE_SIZE);
        if let Some(c) = cursor {
            query = query.after(Cursor::from_string(c));
        }
        let page = self
            .db
            .table::<ConnectedWabaRow>()
            .query(query)
            .await
            .map_err(storage)?;
        let mut targets = Vec::with_capacity(page.items.len());
        for waba in page.items {
            if let Some(target) = self.target_of(waba).await? {
                targets.push(target);
            }
        }
        Ok((targets, page.next.map(|c| c.as_str().to_owned())))
    }
}
