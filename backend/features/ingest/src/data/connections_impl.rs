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
use infra_db::{Cursor, Db, Entity, Error as DbError, Page, Query, Transaction};
use uuid::Uuid;

use crate::data::datasources::db_datasource::{
    ALL_WABAS, ALL_WABAS_PARTITION, CONNECTIONS_BY_WORKSPACE, ConnectedWabaRow,
    MetaAppConnectionRow, WabaClaimRow, WabaPhoneNumberRow, connection_key,
};
use crate::data::repository_impl::{
    DbConnectionRepository, SYSTEM_USER_TOKEN_FIELD, aad, repo_err,
};
use crate::domain::entities::connection::{
    ConnectedWaba, ConnectionView, DataMode, DiscoveredWaba, PhoneNumber, SystemUserToken,
};
use crate::domain::repositories::{
    ClaimError, ConnectionAdmin, PollTarget, PollTargets, RepositoryError,
};

/// Concurrent single-item writes/deletes (Templates can be hundreds).
const WRITE_CONCURRENCY: usize = 10;
/// Retries of the token replace when another write won the race.
const VERSION_RETRIES: usize = 3;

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
    }
}

impl DbConnectionRepository {
    async fn view(&self, row: MetaAppConnectionRow) -> Result<ConnectionView, RepositoryError> {
        let waba_rows: Vec<ConnectedWabaRow> =
            all(&self.db, Query::partition(&row.connection_id)).await?;
        let mut wabas = Vec::with_capacity(waba_rows.len());
        for w in waba_rows {
            let phones: Vec<WabaPhoneNumberRow> =
                all(&self.db, Query::partition(&w.waba_id)).await?;
            wabas.push(ConnectedWaba {
                phone_numbers: phones.into_iter().map(phone).collect(),
                waba_id: w.waba_id,
                name: w.name,
                currency: w.currency,
                timezone_id: w.timezone_id,
                template_count: w.template_count,
                discovered_at: w.discovered_at,
            });
        }
        Ok(ConnectionView {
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
        Ok(())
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
            data_mode: DataMode::Polling.as_str().to_owned(),
            app_id: None,
            app_secret: None,
            system_user_token: Some(sealed),
            token_hint: Some(token.hint()),
            verify_token_sha256: None,
            created_at: now,
            token_updated_at: None,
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
        let table = self.db.table::<MetaAppConnectionRow>();
        let sealed = self
            .cipher
            .seal(
                token.expose().as_bytes(),
                &aad(workspace_id, connection_id, SYSTEM_USER_TOKEN_FIELD),
            )
            .map_err(repo_err)?;
        for _ in 0..VERSION_RETRIES {
            let current = table
                .get_versioned(&connection_key(connection_id))
                .await
                .map_err(repo_err)?
                .filter(|v| v.item.workspace_id == workspace_id)
                .ok_or_else(|| RepositoryError("connection missing".to_owned()))?;
            let mut row = current.item.clone();
            row.system_user_token = Some(sealed.clone());
            row.token_hint = Some(token.hint());
            row.token_updated_at = Some(now);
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

    async fn remove(&self, workspace_id: &str, connection_id: &str) -> Result<(), RepositoryError> {
        let Some(row) = self.row_in_workspace(workspace_id, connection_id).await? else {
            return Ok(());
        };
        let wabas: Vec<ConnectedWabaRow> = all(&self.db, Query::partition(connection_id)).await?;
        for waba in &wabas {
            self.delete_assets(&waba.waba_id).await?;
        }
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
            let Some(row) = self
                .db
                .table::<MetaAppConnectionRow>()
                .get(&connection_key(&waba.connection_id))
                .await
                .map_err(repo_err)?
            else {
                continue;
            };
            let Some(sealed) = &row.system_user_token else {
                continue;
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
                continue;
            };
            targets.push(PollTarget {
                workspace_id: row.workspace_id,
                connection_id: row.connection_id,
                waba_id: waba.waba_id,
                token,
            });
        }
        Ok((targets, page.next.map(|c| c.as_str().to_owned())))
    }
}
