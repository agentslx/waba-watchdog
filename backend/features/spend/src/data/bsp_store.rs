//! BSP invoice submissions over the tables API (ADR-0002), children under
//! their Workspace. The id starts with the submission time, so the newest
//! submission is one reverse query (no scans).

use async_trait::async_trait;
use infra_db::{Db, Entity, Key, Query};
use serde::{Deserialize, Serialize};

use crate::domain::entities::bsp_invoice::{BspInvoice, InvoiceCategory, InvoiceRow};
use crate::domain::repositories::{BspInvoiceRepository, RepoError};

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceRowRow {
    pub category: String,
    #[serde(default)]
    pub market: Option<String>,
    pub volume: i64,
    pub amount_micros: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BspInvoiceRow {
    pub workspace_id: String,
    pub id: String,
    pub period: String,
    pub currency: String,
    pub rows: Vec<InvoiceRowRow>,
    pub created_at: i64,
    pub created_by: String,
}

impl BspInvoiceRow {
    pub fn key_of(workspace_id: &str, id: &str) -> Key {
        Key::new(workspace_id, id)
    }
}

impl Entity for BspInvoiceRow {
    const TABLE: &'static str = "bsp_invoice";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.id)
    }
}

fn to_row(invoice: &BspInvoice) -> BspInvoiceRow {
    BspInvoiceRow {
        workspace_id: invoice.workspace_id.clone(),
        id: invoice.id.clone(),
        period: invoice.period.clone(),
        currency: invoice.currency.clone(),
        rows: invoice
            .rows
            .iter()
            .map(|r| InvoiceRowRow {
                category: r.category.as_str().to_owned(),
                market: r.market.clone(),
                volume: r.volume,
                amount_micros: r.amount_micros,
            })
            .collect(),
        created_at: invoice.created_at,
        created_by: invoice.created_by.clone(),
    }
}

fn from_row(row: BspInvoiceRow) -> Result<BspInvoice, RepoError> {
    let mut rows = Vec::with_capacity(row.rows.len());
    for r in row.rows {
        let category = InvoiceCategory::parse(&r.category)
            .ok_or_else(|| RepoError::Storage(format!("bsp invoice {}: bad category", row.id)))?;
        rows.push(InvoiceRow {
            category,
            market: r.market,
            volume: r.volume,
            amount_micros: r.amount_micros,
        });
    }
    Ok(BspInvoice {
        id: row.id,
        workspace_id: row.workspace_id,
        period: row.period,
        currency: row.currency,
        rows,
        created_at: row.created_at,
        created_by: row.created_by,
    })
}

#[derive(Clone)]
pub struct DbBspInvoices {
    db: Db,
}

impl DbBspInvoices {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl BspInvoiceRepository for DbBspInvoices {
    async fn add(&self, invoice: &BspInvoice) -> Result<(), RepoError> {
        let row = to_row(invoice);
        self.db
            .table::<BspInvoiceRow>()
            .put(&row)
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn get(&self, workspace_id: &str, id: &str) -> Result<Option<BspInvoice>, RepoError> {
        let row = self
            .db
            .table::<BspInvoiceRow>()
            .get(&BspInvoiceRow::key_of(workspace_id, id))
            .await
            .map_err(storage)?;
        row.map(from_row).transpose()
    }

    async fn latest(&self, workspace_id: &str) -> Result<Option<BspInvoice>, RepoError> {
        let page = self
            .db
            .table::<BspInvoiceRow>()
            .query(Query::partition(workspace_id).reverse().limit(1))
            .await
            .map_err(storage)?;
        page.items.into_iter().next().map(from_row).transpose()
    }
}
