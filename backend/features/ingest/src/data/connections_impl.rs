//! `ConnectionAdmin` over the tables API: Polling connections, global WABA
//! claims, discovered WABAs and Phone Numbers (Templates go to `templates`
//! as Observations), and the poll targets (`PollTargets`).
//!
//! Write order on connect: Phone Numbers first (idempotent
//! puts under their WABA), then one transaction with the connection, every
//! WABA claim (put-if-absent: the atomic "one Workspace per WABA" guard)
//! and the WABA rows. A failure before the transaction leaves no claim, so
//! the user can retry.

use async_trait::async_trait;
use futures::{StreamExt, TryStreamExt, stream};
use infra_db::{
    Cursor, Db, Entity, Error as DbError, MAX_TRANSACTION_ITEMS, Page, Query, Transaction,
};
use uuid::Uuid;

use crate::data::coverage_impl::{DbCoverageWatermarks, polled_row};
use crate::data::datasources::db_datasource::{
    ALL_WABAS, ALL_WABAS_PARTITION, CONNECTIONS_BY_WORKSPACE, ConnectedWabaRow,
    ConnectionHealthRow, MetaAppConnectionRow, WabaClaimRow, WabaPhoneNumberRow, connection_key,
};
use crate::data::health_impl::{DbHealthStore, waba_health};
use crate::data::repository_impl::{
    APP_SECRET_FIELD, DbConnectionRepository, SYSTEM_USER_TOKEN_FIELD, aad, new_verify_token,
    repo_err,
};
use crate::domain::entities::connection::{
    AppSecret, ConnectedWaba, ConnectionView, DataMode, DiscoveredWaba, PhoneNumber,
    SystemUserToken, WebhookSetup,
};
use crate::domain::entities::coverage_watermark::DataKind;
use crate::domain::entities::meta_app_connection::hash_verify_token;
use crate::domain::repositories::{
    ClaimError, ConnectionAdmin, PollTarget, PollTargets, RepositoryError,
};

/// Concurrent single-item writes/deletes (Templates can be hundreds).
const WRITE_CONCURRENCY: usize = 10;
/// Retries of the token replace when another write won the race.
const VERSION_RETRIES: usize = 3;
/// Meta's `pricing_analytics` bucket size (half-hour floor of the switch time).
const HALF_HOUR_SECS: i64 = 1_800;

/// Every item of a query, following cursors.
async fn all<T: Entity>(db: &Db, query: Query) -> Result<Vec<T>, RepositoryError> {
    let table = db.table::<T>();
    let mut items = Vec::new();
    let mut page: Page<T> = table.query(query.clone()).await.map_err(repo_err)?;
    loop {
        items.append(&mut page.items);
        match page.next.take() {
            Some(cursor) => {
                page = table
                    .query(query.clone().after(cursor))
                    .await
                    .map_err(repo_err)?;
            }
            None => return Ok(items),
        }
    }
}

fn phone(row: WabaPhoneNumberRow) -> PhoneNumber {
    PhoneNumber {
        phone_number_id: row.phone_number_id,
        display_phone_number: row.display_phone_number,
        verified_name: row.verified_name,
        quality_rating: row.quality_rating,
        quality_checked_at: row.quality_checked_at,
        quality_changed_at: row.quality_changed_at,
    }
}

impl DbConnectionRepository {
    async fn view(&self, row: MetaAppConnectionRow) -> Result<ConnectionView, RepositoryError> {
        let waba_rows: Vec<ConnectedWabaRow> =
            all(&self.db, Query::partition(&row.connection_id)).await?;
        let health = DbHealthStore::new(self.db.clone())
            .rows(&row.connection_id)
            .await?;
        let mut wabas = Vec::with_capacity(waba_rows.len());
        for w in waba_rows {
            let phones: Vec<WabaPhoneNumberRow> =
                all(&self.db, Query::partition(&w.waba_id)).await?;
            wabas.push(ConnectedWaba {
                health: waba_health(&health, &w.waba_id),
                phone_numbers: phones.into_iter().map(phone).collect(),
                waba_id: w.waba_id,
                name: w.name,
                currency: w.currency,
                timezone_id: w.timezone_id,
                template_count: w.template_count,
                discovered_at: w.discovered_at,
            });
        }
        let webhook =
            (row.app_secret.is_some() && row.verify_token_sha256.is_some()).then(|| WebhookSetup {
                app_id: row.app_id.clone(),
                configured_at: row.webhook_configured_at.or(Some(row.created_at)),
            });
        Ok(ConnectionView {
            webhook,
            data_mode: DataMode::parse(&row.data_mode)
                .ok_or_else(|| RepositoryError("stored data mode is invalid".to_owned()))?,
            connection_id: row.connection_id,
            workspace_id: row.workspace_id,
            token_hint: row.token_hint,
            created_at: row.created_at,
            token_updated_at: row.token_updated_at,
            wabas,
        })
    }

    async fn row_in_workspace(
        &self,
        workspace_id: &str,
        connection_id: &str,
    ) -> Result<Option<MetaAppConnectionRow>, RepositoryError> {
        Ok(self
            .db
            .table::<MetaAppConnectionRow>()
            .get(&connection_key(connection_id))
            .await
            .map_err(repo_err)?
            .filter(|row| row.workspace_id == workspace_id))
    }

    async fn put_assets(&self, waba: &DiscoveredWaba, now: i64) -> Result<(), RepositoryError> {
        let phones = waba
            .phone_numbers
            .iter()
            .map(|p| WabaPhoneNumberRow {
                waba_id: waba.waba_id.clone(),
                phone_number_id: p.phone_number_id.clone(),
                display_phone_number: p.display_phone_number.clone(),
                verified_name: p.verified_name.clone(),
                quality_rating: p.quality_rating.clone(),
                discovered_at: now,
                quality_known: None,
                quality_revision: 0,
                quality_checked_at: Some(now),
                quality_changed_at: None,
            })
            .collect::<Vec<_>>();
        stream::iter(phones)
            .map(|row| async move { self.db.table::<WabaPhoneNumberRow>().put(&row).await })
            .buffer_unordered(WRITE_CONCURRENCY)
            .try_collect::<Vec<_>>()
            .await
            .map_err(repo_err)?;
        Ok(())
    }

    /// Read-modify-write of the Workspace's connection row with a version
    /// check (retried when another write won the race).
    async fn update_row(
        &self,
        workspace_id: &str,
        connection_id: &str,
        change: impl Fn(&mut MetaAppConnectionRow) -> Result<(), RepositoryError>,
    ) -> Result<(), RepositoryError> {
        let table = self.db.table::<MetaAppConnectionRow>();
        for _ in 0..VERSION_RETRIES {
            let current = table
                .get_versioned(&connection_key(connection_id))
                .await
                .map_err(repo_err)?
                .filter(|v| v.item.workspace_id == workspace_id)
                .ok_or_else(|| RepositoryError("connection missing".to_owned()))?;
            let mut row = current.item.clone();
            change(&mut row)?;
            match table.put_if_version(&row, &current.version).await {
                Ok(_) => return Ok(()),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(repo_err(e)),
            }
        }
        Err(RepositoryError(
            "connection update kept conflicting".to_owned(),
        ))
    }

    /// A new connection: the token sealed, every WABA claimed (put-if-absent)
    /// in one transaction with the connection and WABA rows.
    async fn create_with(
        &self,
        workspace_id: &str,
        mode: DataMode,
        app_id: Option<&str>,
        token: &SystemUserToken,
        wabas: &[DiscoveredWaba],
        now: i64,
    ) -> Result<ConnectionView, ClaimError> {
        let connection_id = Uuid::new_v4().to_string();
        let sealed = self
            .cipher
            .seal(
                token.expose().as_bytes(),
                &aad(workspace_id, &connection_id, SYSTEM_USER_TOKEN_FIELD),
            )
            .map_err(repo_err)?;
        for waba in wabas {
            self.put_assets(waba, now).await?;
        }
        let row = MetaAppConnectionRow {
            connection_id: connection_id.clone(),
            workspace_id: workspace_id.to_owned(),
            data_mode: mode.as_str().to_owned(),
            app_id: app_id.map(str::to_owned),
            app_secret: None,
            system_user_token: Some(sealed),
            // A Tech Provider token is never shown, not even its last 4.
            token_hint: (mode == DataMode::Polling).then(|| token.hint()),
            verify_token_sha256: None,
            created_at: now,
            token_updated_at: None,
            webhook_configured_at: None,
        };
        let mut tx = Transaction::new().put_if_absent(&row);
        for waba in wabas {
            tx = tx
                .put_if_absent(&WabaClaimRow {
                    waba_id: waba.waba_id.clone(),
                    workspace_id: workspace_id.to_owned(),
                    connection_id: connection_id.clone(),
                    claimed_at: now,
                })
                .put(&ConnectedWabaRow {
                    connection_id: connection_id.clone(),
                    waba_id: waba.waba_id.clone(),
                    workspace_id: workspace_id.to_owned(),
                    name: waba.name.clone(),
                    currency: waba.currency.clone(),
                    timezone_id: waba.timezone_id.clone(),
                    template_count: u32::try_from(waba.templates.len()).unwrap_or(u32::MAX),
                    discovered_at: now,
                });
        }
        match self.db.transact(tx).await {
            Ok(()) => {}
            Err(DbError::ConditionFailed) => return Err(ClaimError::WabaTaken),
            Err(e) => return Err(ClaimError::Repository(repo_err(e))),
        }
        Ok(self.view(row).await?)
    }

    async fn delete_assets(&self, waba_id: &str) -> Result<(), RepositoryError> {
        let phones: Vec<WabaPhoneNumberRow> = all(&self.db, Query::partition(waba_id)).await?;
        stream::iter(phones)
            .map(|row| async move {
                self.db
                    .table::<WabaPhoneNumberRow>()
                    .delete(&row.key())
                    .await
            })
            .buffer_unordered(WRITE_CONCURRENCY)
            .try_collect::<Vec<_>>()
            .await
            .map_err(repo_err)?;
        DbCoverageWatermarks::new(self.db.clone())
            .forget(waba_id)
            .await
    }
}

#[async_trait]
impl ConnectionAdmin for DbConnectionRepository {
    async fn waba_owner(&self, waba_id: &str) -> Result<Option<String>, RepositoryError> {
        Ok(self
            .db
            .table::<WabaClaimRow>()
            .get(&WabaClaimRow::key_of(waba_id))
            .await
            .map_err(repo_err)?
            .map(|claim| claim.workspace_id))
    }

    async fn create_polling(
        &self,
        workspace_id: &str,
        token: &SystemUserToken,
        wabas: &[DiscoveredWaba],
        now: i64,
    ) -> Result<ConnectionView, ClaimError> {
        self.create_with(workspace_id, DataMode::Polling, None, token, wabas, now)
            .await
    }

    async fn create_tech_provider(
        &self,
        workspace_id: &str,
        app_id: &str,
        token: &SystemUserToken,
        wabas: &[DiscoveredWaba],
        now: i64,
    ) -> Result<ConnectionView, ClaimError> {
        let mode = DataMode::TechProvider;
        self.create_with(workspace_id, mode, Some(app_id), token, wabas, now)
            .await
    }

    async fn list(&self, workspace_id: &str) -> Result<Vec<ConnectionView>, RepositoryError> {
        let rows: Vec<MetaAppConnectionRow> = all(
            &self.db,
            Query::index(CONNECTIONS_BY_WORKSPACE, workspace_id),
        )
        .await?;
        let mut views = Vec::with_capacity(rows.len());
        for row in rows {
            views.push(self.view(row).await?);
        }
        views.sort_by(|a, b| {
            (a.created_at, &a.connection_id).cmp(&(b.created_at, &b.connection_id))
        });
        Ok(views)
    }

    async fn find_in_workspace(
        &self,
        workspace_id: &str,
        connection_id: &str,
    ) -> Result<Option<ConnectionView>, RepositoryError> {
        match self.row_in_workspace(workspace_id, connection_id).await? {
            Some(row) => Ok(Some(self.view(row).await?)),
            None => Ok(None),
        }
    }

    async fn replace_token(
        &self,
        workspace_id: &str,
        connection_id: &str,
        token: &SystemUserToken,
        now: i64,
    ) -> Result<(), RepositoryError> {
        let sealed = self
            .cipher
            .seal(
                token.expose().as_bytes(),
                &aad(workspace_id, connection_id, SYSTEM_USER_TOKEN_FIELD),
            )
            .map_err(repo_err)?;
        self.update_row(workspace_id, connection_id, |row| {
            row.system_user_token = Some(sealed.clone());
            row.token_hint = Some(token.hint());
            row.token_updated_at = Some(now);
            Ok(())
        })
        .await
    }

    async fn token(
        &self,
        workspace_id: &str,
        connection_id: &str,
    ) -> Result<Option<SystemUserToken>, RepositoryError> {
        let Some(row) = self.row_in_workspace(workspace_id, connection_id).await? else {
            return Ok(None);
        };
        let Some(sealed) = &row.system_user_token else {
            return Ok(None);
        };
        let plain = self
            .cipher
            .open(
                sealed,
                &aad(workspace_id, connection_id, SYSTEM_USER_TOKEN_FIELD),
            )
            .map_err(repo_err)?;
        let plain = String::from_utf8(plain).map_err(repo_err)?;
        Ok(SystemUserToken::parse(&plain))
    }

    async fn enable_webhook(
        &self,
        workspace_id: &str,
        connection_id: &str,
        app_id: &str,
        secret: &AppSecret,
        now: i64,
    ) -> Result<String, RepositoryError> {
        let sealed = self
            .cipher
            .seal(
                secret.expose().as_bytes(),
                &aad(workspace_id, connection_id, APP_SECRET_FIELD),
            )
            .map_err(repo_err)?;
        let verify_token = new_verify_token();
        let verify_hash = hash_verify_token(&verify_token);
        self.update_row(workspace_id, connection_id, |row| {
            row.data_mode = DataMode::Webhook.as_str().to_owned();
            row.app_id = Some(app_id.to_owned());
            row.app_secret = Some(sealed.clone());
            row.verify_token_sha256 = Some(verify_hash.clone());
            row.webhook_configured_at = Some(now);
            Ok(())
        })
        .await?;
        Ok(verify_token)
    }

    async fn rotate_verify_token(
        &self,
        workspace_id: &str,
        connection_id: &str,
        now: i64,
    ) -> Result<String, RepositoryError> {
        let verify_token = new_verify_token();
        let verify_hash = hash_verify_token(&verify_token);
        self.update_row(workspace_id, connection_id, |row| {
            if row.app_secret.is_none() {
                return Err(RepositoryError("connection is not in webhook mode".into()));
            }
            row.verify_token_sha256 = Some(verify_hash.clone());
            row.webhook_configured_at = Some(now);
            Ok(())
        })
        .await?;
        Ok(verify_token)
    }

    async fn disable_webhook(
        &self,
        workspace_id: &str,
        connection_id: &str,
        now: i64,
    ) -> Result<(), RepositoryError> {
        let table = self.db.table::<MetaAppConnectionRow>();
        let floor = now - now.rem_euclid(HALF_HOUR_SECS);
        // ADR-0002 caps one transaction at 100 writes: the mode change takes
        // one item, so only the first 99 WABA marks fit with it.
        let marks_with_mode = MAX_TRANSACTION_ITEMS - 1;
        let mut wabas = None;
        for _ in 0..VERSION_RETRIES {
            let current = table
                .get_versioned(&connection_key(connection_id))
                .await
                .map_err(repo_err)?
                .filter(|v| v.item.workspace_id == workspace_id)
                .ok_or_else(|| RepositoryError("connection missing".to_owned()))?;
            let all_wabas: Vec<ConnectedWabaRow> =
                all(&self.db, Query::partition(connection_id)).await?;
            let mut row = current.item.clone();
            row.data_mode = DataMode::Polling.as_str().to_owned();
            row.app_secret = None;
            row.verify_token_sha256 = None;
            row.webhook_configured_at = None;
            let mut tx = Transaction::new().put_if_version(&row, &current.version);
            for waba in all_wabas.iter().take(marks_with_mode) {
                tx = tx.put(&polled_row(
                    &waba.waba_id,
                    DataKind::PricingAnalytics,
                    floor,
                ));
            }
            match self.db.transact(tx).await {
                Ok(()) => {
                    wabas = Some(all_wabas);
                    break;
                }
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(repo_err(e)),
            }
        }
        let Some(wabas) = wabas else {
            return Err(RepositoryError(
                "connection update kept conflicting".to_owned(),
            ));
        };
        // Remaining marks go in follow-up transactions of at most 100 items.
        // A failed chunk is logged with the unmarked WABAs and skipped: the
        // mode change already succeeded and the missing mark only means the
        // next poll may cover an already webhook-billed window.
        let mut start = wabas.len().min(marks_with_mode);
        while start < wabas.len() {
            let end = (start + MAX_TRANSACTION_ITEMS).min(wabas.len());
            let mut tx = Transaction::new();
            for waba in &wabas[start..end] {
                tx = tx.put(&polled_row(
                    &waba.waba_id,
                    DataKind::PricingAnalytics,
                    floor,
                ));
            }
            if let Err(e) = self.db.transact(tx).await {
                let unmarked: Vec<&str> =
                    wabas[start..].iter().map(|w| w.waba_id.as_str()).collect();
                tracing::warn!(
                    connection_id = %connection_id,
                    unmarked_waba_ids = ?unmarked,
                    error = %e,
                    "pricing_analytics marks not written for some WABAs"
                );
            }
            start = end;
        }
        Ok(())
    }

    async fn remove(&self, workspace_id: &str, connection_id: &str) -> Result<(), RepositoryError> {
        let Some(row) = self.row_in_workspace(workspace_id, connection_id).await? else {
            return Ok(());
        };
        let wabas: Vec<ConnectedWabaRow> = all(&self.db, Query::partition(connection_id)).await?;
        for waba in &wabas {
            self.delete_assets(&waba.waba_id).await?;
        }
        let health = DbHealthStore::new(self.db.clone())
            .rows(connection_id)
            .await?;
        stream::iter(health)
            .map(|row| async move {
                self.db
                    .table::<ConnectionHealthRow>()
                    .delete(&row.key())
                    .await
            })
            .buffer_unordered(WRITE_CONCURRENCY)
            .try_collect::<Vec<_>>()
            .await
            .map_err(repo_err)?;
        let mut tx = Transaction::new().delete::<MetaAppConnectionRow>(&row.key());
        for waba in &wabas {
            tx = tx
                .delete::<WabaClaimRow>(&WabaClaimRow::key_of(&waba.waba_id))
                .delete::<ConnectedWabaRow>(&waba.key());
        }
        self.db.transact(tx).await.map_err(repo_err)
    }
}

/// WABAs per poll page.
const POLL_PAGE_SIZE: usize = 50;

#[async_trait]
impl PollTargets for DbConnectionRepository {
    async fn page(
        &self,
        cursor: Option<String>,
    ) -> Result<(Vec<PollTarget>, Option<String>), RepositoryError> {
        let mut query = Query::index(ALL_WABAS, ALL_WABAS_PARTITION).limit(POLL_PAGE_SIZE);
        if let Some(c) = cursor {
            query = query.after(Cursor::from_string(c));
        }
        let page = self
            .db
            .table::<ConnectedWabaRow>()
            .query(query)
            .await
            .map_err(repo_err)?;
        let mut targets = Vec::with_capacity(page.items.len());
        for waba in page.items {
            if let Some(t) = self.target_of(waba).await? {
                targets.push(t);
            }
        }
        Ok((targets, page.next.map(|c| c.as_str().to_owned())))
    }

    async fn find(
        &self,
        connection_id: &str,
        waba_id: &str,
    ) -> Result<Option<PollTarget>, RepositoryError> {
        let waba = self
            .db
            .table::<ConnectedWabaRow>()
            .get(&infra_db::Key::new(connection_id, waba_id))
            .await
            .map_err(repo_err)?;
        match waba {
            Some(w) => self.target_of(w).await,
            None => Ok(None),
        }
    }
}

impl DbConnectionRepository {
    /// The WABA with its connection's token opened; `None` without a
    /// usable token.
    async fn target_of(
        &self,
        waba: ConnectedWabaRow,
    ) -> Result<Option<PollTarget>, RepositoryError> {
        let Some(row) = self
            .db
            .table::<MetaAppConnectionRow>()
            .get(&connection_key(&waba.connection_id))
            .await
            .map_err(repo_err)?
        else {
            return Ok(None);
        };
        let Some(sealed) = &row.system_user_token else {
            return Ok(None);
        };
        let aad = aad(
            &row.workspace_id,
            &row.connection_id,
            SYSTEM_USER_TOKEN_FIELD,
        );
        let token = match self.cipher.open(sealed, &aad) {
            Ok(plain) => String::from_utf8(plain)
                .ok()
                .and_then(|t| SystemUserToken::parse(&t)),
            Err(_) => None,
        };
        let Some(token) = token else {
            tracing::error!(connection_id = %row.connection_id, "stored token unreadable, WABA not polled");
            return Ok(None);
        };
        Ok(Some(PollTarget {
            workspace_id: row.workspace_id,
            connection_id: row.connection_id,
            waba_id: waba.waba_id,
            data_mode: DataMode::parse(&row.data_mode).unwrap_or(DataMode::Polling),
            token,
        }))
    }
}
