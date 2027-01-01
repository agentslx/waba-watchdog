//! `templates` analytics repositories over the tables API (ticket 38):
//! consent, targets (ingest tables), daily volume, webhook volume,
//! watermark, Rate Cards and FX rates.

use std::sync::Arc;

use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog};
use infra_cipher::{Aad, Cipher};
use infra_db::{Cursor, Db, Entity, Error as DbError, Key, Query, Range, Transaction};
use shared_entities::cost_impact::{FxSnapshot, RateCardSnapshot, RateMarketSnapshot};

use crate::data::datasources::analytics_datasource::{
    ALL_WABAS, ALL_WABAS_PARTITION, AnalyticsWatermarkRow, ConnectedWabaTargetRow, FxSnapshotRow,
    MetaAppConnectionTargetRow, RateCardSnapshotRow, RateMarketRow, TemplateAnalyticsConsentRow,
    TemplateAnalyticsDailyRow, TemplateWebhookVolumeDailyRow, TemplateWebhookVolumeSeenRow,
    WATERMARK_KIND, WATERMARK_WRITER,
};
use crate::data::datasources::template_state_datasource::TemplateStateRow;
use crate::domain::entities::analytics::{AnalyticsConsent, AnalyticsTarget, MetaToken, VolumeDay};
use crate::domain::repositories::{
    AnalyticsConsentRepository, CostImpactData, StoreError, TemplateAnalyticsStore,
    TemplateAnalyticsTargets, VolumeAttempt,
};

const PAGE_SIZE: usize = 50;
const SEEN_TTL_SECS: i64 = 35 * 86_400;
const SYSTEM_USER_TOKEN_FIELD: &str = "system_user_token";
const RATE_CARDS_PARTITION: &str = "rate_card";
const FX_PARTITION: &str = "fx_rate";

fn storage(e: impl std::fmt::Display) -> StoreError {
    StoreError::Storage(e.to_string())
}

fn written(e: DbError) -> StoreError {
    match e {
        DbError::ConditionFailed => StoreError::Conflict,
        e => storage(e),
    }
}

#[derive(Clone)]
pub struct DbAnalytics {
    db: Db,
    cipher: Arc<dyn Cipher>,
    audit: AuditLog,
}

impl DbAnalytics {
    pub fn new(db: Db, cipher: Arc<dyn Cipher>) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
            cipher,
        }
    }

    async fn all_pages<T: Entity>(&self, query: Query) -> Result<Vec<T>, StoreError> {
        let table = self.db.table::<T>();
        let mut out = Vec::new();
        let mut after: Option<Cursor> = None;
        loop {
            let mut q = query.clone().limit(100);
            if let Some(c) = after.take() {
                q = q.after(c);
            }
            let page = table.query(q).await.map_err(storage)?;
            out.extend(page.items);
            match page.next {
                Some(c) => after = Some(c),
                None => return Ok(out),
            }
        }
    }

    async fn target_of(
        &self,
        waba: ConnectedWabaTargetRow,
    ) -> Result<Option<AnalyticsTarget>, StoreError> {
        let Some(conn) = self
            .db
            .table::<MetaAppConnectionTargetRow>()
            .get(&Key::single(&waba.connection_id))
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        let Some(sealed) = &conn.system_user_token else {
            return Ok(None);
        };
        let aad = Aad::new(&[
            &conn.workspace_id,
            &conn.connection_id,
            SYSTEM_USER_TOKEN_FIELD,
        ]);
        let token = match self.cipher.open(sealed, &aad) {
            Ok(plain) => String::from_utf8(plain).ok().and_then(MetaToken::parse),
            Err(_) => None,
        };
        let Some(token) = token else {
            tracing::error!(
                connection_id = %conn.connection_id,
                "stored token unreadable, WABA not used for template analytics"
            );
            return Ok(None);
        };
        Ok(Some(AnalyticsTarget {
            workspace_id: waba.workspace_id,
            connection_id: waba.connection_id,
            waba_id: waba.waba_id,
            currency: waba.currency,
            token,
        }))
    }
}

#[async_trait]
impl TemplateAnalyticsTargets for DbAnalytics {
    async fn page(
        &self,
        cursor: Option<String>,
    ) -> Result<(Vec<AnalyticsTarget>, Option<String>), StoreError> {
        let mut query = Query::index(ALL_WABAS, ALL_WABAS_PARTITION).limit(PAGE_SIZE);
        if let Some(c) = cursor {
            query = query.after(Cursor::from_string(c));
        }
        let page = self
            .db
            .table::<ConnectedWabaTargetRow>()
            .query(query)
            .await
            .map_err(storage)?;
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
        workspace_id: &str,
        connection_id: &str,
        waba_id: &str,
    ) -> Result<Option<AnalyticsTarget>, StoreError> {
        let Some(waba) = self
            .db
            .table::<ConnectedWabaTargetRow>()
            .get(&Key::new(connection_id, waba_id))
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        if waba.workspace_id != workspace_id {
            return Ok(None);
        }
        self.target_of(waba).await
    }

    async fn waba_currency(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let rows: Vec<ConnectedWabaTargetRow> = self
            .all_pages(Query::index(ALL_WABAS, ALL_WABAS_PARTITION).between(waba_id, waba_id))
            .await?;
        Ok(rows
            .into_iter()
            .find(|r| r.workspace_id == workspace_id)
            .and_then(|r| r.currency))
    }
}

#[async_trait]
impl AnalyticsConsentRepository for DbAnalytics {
    async fn get(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<Option<AnalyticsConsent>, StoreError> {
        let row = self
            .db
            .table::<TemplateAnalyticsConsentRow>()
            .get(&Key::new(workspace_id, waba_id))
            .await
            .map_err(storage)?;
        Ok(row.map(|r| AnalyticsConsent {
            workspace_id: r.workspace_id,
            waba_id: r.waba_id,
            connection_id: r.connection_id,
            consented_by_id: r.consented_by_id,
            consented_by_email: r.consented_by_email,
            consented_at: r.consented_at,
        }))
    }

    async fn list(&self, workspace_id: &str) -> Result<Vec<AnalyticsConsent>, StoreError> {
        let rows: Vec<TemplateAnalyticsConsentRow> =
            self.all_pages(Query::partition(workspace_id)).await?;
        Ok(rows
            .into_iter()
            .map(|r| AnalyticsConsent {
                workspace_id: r.workspace_id,
                waba_id: r.waba_id,
                connection_id: r.connection_id,
                consented_by_id: r.consented_by_id,
                consented_by_email: r.consented_by_email,
                consented_at: r.consented_at,
            })
            .collect())
    }

    async fn save(&self, consent: &AnalyticsConsent) -> Result<(), StoreError> {
        let row = TemplateAnalyticsConsentRow {
            workspace_id: consent.workspace_id.clone(),
            waba_id: consent.waba_id.clone(),
            connection_id: consent.connection_id.clone(),
            consented_by_id: consent.consented_by_id.clone(),
            consented_by_email: consent.consented_by_email.clone(),
            consented_at: consent.consented_at,
        };
        let entry = AuditEntry::new(
            consent.consented_at,
            Actor::new(&consent.consented_by_id, &consent.consented_by_email),
            "template_analytics.consent",
            &format!("template_analytics.{}", consent.waba_id),
        )
        .workspace(Some(&consent.workspace_id))
        .change(
            serde_json::Value::Null,
            serde_json::to_value(consent).unwrap_or(serde_json::Value::Null),
        );
        let tx = Transaction::new().put_if_absent(&row);
        self.db
            .transact(self.audit.stage(tx, &entry))
            .await
            .map_err(written)
    }
}

fn volume_row(row: &VolumeDay) -> TemplateAnalyticsDailyRow {
    TemplateAnalyticsDailyRow {
        workspace_id: String::new(),
        waba_id: row.waba_id.clone(),
        template_id: row.template_id.clone(),
        date: row.date.clone(),
        sent: row.sent,
        delivered: row.delivered,
    }
}

#[async_trait]
impl TemplateAnalyticsStore for DbAnalytics {
    async fn templates_of_waba(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<Vec<String>, StoreError> {
        let rows: Vec<TemplateStateRow> = self.all_pages(Query::partition(workspace_id)).await?;
        Ok(rows
            .into_iter()
            .filter(|r| r.waba_id == waba_id)
            .map(|r| r.template_id)
            .collect())
    }

    async fn watermark(&self, waba_id: &str) -> Result<Option<i64>, StoreError> {
        let row = self
            .db
            .table::<AnalyticsWatermarkRow>()
            .get(&AnalyticsWatermarkRow::key_of(waba_id))
            .await
            .map_err(storage)?;
        Ok(row.map(|r| r.at))
    }

    async fn set_watermark(&self, waba_id: &str, at: i64) -> Result<(), StoreError> {
        let row = AnalyticsWatermarkRow {
            waba_id: waba_id.to_owned(),
            kind: WATERMARK_KIND.to_owned(),
            writer: WATERMARK_WRITER.to_owned(),
            source: "polling".to_owned(),
            at,
            last_event_at: None,
        };
        self.db
            .table::<AnalyticsWatermarkRow>()
            .put(&row)
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn save_analytics_volumes(
        &self,
        workspace_id: &str,
        rows: &[VolumeDay],
    ) -> Result<(), StoreError> {
        let table = self.db.table::<TemplateAnalyticsDailyRow>();
        for row in rows {
            let mut r = volume_row(row);
            r.workspace_id = workspace_id.to_owned();
            table.put(&r).await.map_err(storage)?;
        }
        Ok(())
    }

    async fn analytics_volumes(
        &self,
        workspace_id: &str,
        template_id: &str,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<VolumeDay>, StoreError> {
        let page = self
            .db
            .table::<TemplateAnalyticsDailyRow>()
            .query(Query::partition(workspace_id).between(
                format!("{template_id}#{from_date}"),
                format!("{template_id}#{to_date}~"),
            ))
            .await
            .map_err(storage)?;
        Ok(page
            .items
            .into_iter()
            .map(|r| VolumeDay {
                waba_id: r.waba_id,
                template_id: r.template_id,
                date: r.date,
                sent: r.sent,
                delivered: r.delivered,
            })
            .collect())
    }

    async fn webhook_volumes(
        &self,
        workspace_id: &str,
        template_id: &str,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<VolumeDay>, StoreError> {
        let page = self
            .db
            .table::<TemplateWebhookVolumeDailyRow>()
            .query(Query::partition(workspace_id).between(
                format!("{template_id}#{from_date}"),
                format!("{template_id}#{to_date}~"),
            ))
            .await
            .map_err(storage)?;
        Ok(page
            .items
            .into_iter()
            .map(|r| VolumeDay {
                waba_id: r.waba_id,
                template_id: r.template_id,
                date: r.date,
                sent: 0,
                delivered: r.delivered,
            })
            .collect())
    }

    async fn try_record_webhook_volume(
        &self,
        workspace_id: &str,
        waba_id: &str,
        template_id: &str,
        wamid: &str,
        date: &str,
        at: i64,
    ) -> Result<VolumeAttempt, StoreError> {
        let seen_table = self.db.table::<TemplateWebhookVolumeSeenRow>();
        let daily_table = self.db.table::<TemplateWebhookVolumeDailyRow>();
        let seen_key = Key::new(workspace_id, wamid);
        let daily_key = TemplateWebhookVolumeDailyRow::key_of(workspace_id, template_id, date);
        if seen_table.get(&seen_key).await.map_err(storage)?.is_some() {
            return Ok(VolumeAttempt::Duplicate);
        }
        let current = daily_table
            .get_versioned(&daily_key)
            .await
            .map_err(storage)?;
        let mut tx = Transaction::new().put_if_absent(&TemplateWebhookVolumeSeenRow {
            workspace_id: workspace_id.to_owned(),
            wamid: wamid.to_owned(),
            expires_at: at + SEEN_TTL_SECS,
        });
        tx = match current {
            Some(versioned) => {
                let mut next = versioned.item.clone();
                next.delivered += 1;
                tx.put_if_version(&next, &versioned.version)
            }
            None => tx.put_if_absent(&TemplateWebhookVolumeDailyRow {
                workspace_id: workspace_id.to_owned(),
                waba_id: waba_id.to_owned(),
                template_id: template_id.to_owned(),
                date: date.to_owned(),
                delivered: 1,
            }),
        };
        match self.db.transact(tx).await {
            Ok(()) => Ok(VolumeAttempt::Counted),
            // Another writer moved the daily row (or counted this wamid
            // first): one atomic attempt, the use case decides to retry.
            Err(DbError::ConditionFailed) => Ok(VolumeAttempt::Conflict),
            Err(e) => Err(storage(e)),
        }
    }
}

fn snapshot_row(row: RateCardSnapshotRow) -> RateCardSnapshot {
    RateCardSnapshot {
        id: row.id,
        effective_from: row.effective_from,
        source: row.source,
        uploaded_at: row.uploaded_at,
        markets: row
            .markets
            .into_iter()
            .map(|m: RateMarketRow| RateMarketSnapshot {
                currency: m.currency,
                marketing: m.marketing,
                utility: m.utility,
                authentication: m.authentication,
                authentication_international: m.authentication_international,
            })
            .collect(),
    }
}

#[async_trait]
impl CostImpactData for DbAnalytics {
    async fn rate_cards(&self) -> Result<Vec<RateCardSnapshot>, StoreError> {
        let rows: Vec<RateCardSnapshotRow> = self
            .all_pages(Query::partition(RATE_CARDS_PARTITION))
            .await?;
        Ok(rows.into_iter().map(snapshot_row).collect())
    }

    async fn fx_at_or_before(&self, date: &str) -> Result<Option<FxSnapshot>, StoreError> {
        let page = self
            .db
            .table::<FxSnapshotRow>()
            .query(
                Query::partition(FX_PARTITION)
                    .range(Range::AtMost(date.to_owned()))
                    .reverse()
                    .limit(1),
            )
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().next().map(|r| FxSnapshot {
            date: r.date,
            rates: r.rates,
        }))
    }
}
