//! Rate Card versions in the single table (ADR-0002): one item per
//! version, all under one partition, so "every version" is one query.

use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog};
use infra_db::{Cursor, Db, Entity, Key, Query, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::domain::entities::rate_card::{
    Countries, EffectiveDate, MarketRates, Operator, RateCard, RateCardSource, Rates,
};
use crate::domain::repositories::{RateCardRepository, RepoError};

/// Every version lives under this parent.
const ALL: &str = "rate_card";
/// `countries` value of the every-other-country Market.
const EVERY_OTHER: &str = "*";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperatorRow {
    pub id: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketRow {
    pub market: String,
    /// ISO alpha-2 codes, or `["*"]`.
    pub countries: Vec<String>,
    pub currency: String,
    /// Micros; `None` = no rate.
    pub marketing: Option<i64>,
    pub utility: Option<i64>,
    pub authentication: Option<i64>,
    pub authentication_international: Option<i64>,
}

/// One Rate Card version.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateCardRow {
    pub id: String,
    /// `YYYY-MM-DD`.
    pub effective_from: String,
    /// `repo` | `upload`.
    pub source: String,
    pub uploaded_at: i64,
    pub uploaded_by: Option<OperatorRow>,
    pub reason: Option<String>,
    pub markets: Vec<MarketRow>,
}

impl Entity for RateCardRow {
    const TABLE: &'static str = "rate_card_version";
    fn key(&self) -> Key {
        Key::new(ALL, &self.id)
    }
}

fn to_row(c: &RateCard) -> RateCardRow {
    RateCardRow {
        id: c.id.clone(),
        effective_from: c.effective_from.as_str(),
        source: c.source.as_str().to_owned(),
        uploaded_at: c.uploaded_at,
        uploaded_by: c.uploaded_by.as_ref().map(|o| OperatorRow {
            id: o.id.clone(),
            email: o.email.clone(),
        }),
        reason: c.reason.clone(),
        markets: c
            .markets
            .iter()
            .map(|m| MarketRow {
                market: m.market.clone(),
                countries: match &m.countries {
                    Countries::Listed(l) => l.clone(),
                    Countries::EveryOther => vec![EVERY_OTHER.to_owned()],
                },
                currency: m.currency.clone(),
                marketing: m.rates.marketing,
                utility: m.rates.utility,
                authentication: m.rates.authentication,
                authentication_international: m.rates.authentication_international,
            })
            .collect(),
    }
}

fn from_row(r: RateCardRow) -> Result<RateCard, RepoError> {
    let bad = |what: &str| RepoError::Storage(format!("rate card {}: bad {what}", r.id));
    Ok(RateCard {
        effective_from: EffectiveDate::parse(&r.effective_from).ok_or_else(|| bad("date"))?,
        source: RateCardSource::parse(&r.source).ok_or_else(|| bad("source"))?,
        uploaded_at: r.uploaded_at,
        uploaded_by: r.uploaded_by.map(|o| Operator {
            id: o.id,
            email: o.email,
        }),
        reason: r.reason,
        markets: r
            .markets
            .into_iter()
            .map(|m| MarketRates {
                market: m.market,
                countries: if m.countries == [EVERY_OTHER] {
                    Countries::EveryOther
                } else {
                    Countries::Listed(m.countries)
                },
                currency: m.currency,
                rates: Rates {
                    marketing: m.marketing,
                    utility: m.utility,
                    authentication: m.authentication,
                    authentication_international: m.authentication_international,
                },
            })
            .collect(),
        id: r.id,
    })
}

fn storage(e: infra_db::Error) -> RepoError {
    match e {
        infra_db::Error::ConditionFailed => RepoError::Exists,
        e => RepoError::Storage(e.to_string()),
    }
}

pub struct DbRateCards {
    db: Db,
    audit: AuditLog,
}

impl DbRateCards {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
        }
    }
}

#[async_trait]
impl RateCardRepository for DbRateCards {
    async fn all(&self) -> Result<Vec<RateCard>, RepoError> {
        let table = self.db.table::<RateCardRow>();
        let mut out = Vec::new();
        let mut after: Option<Cursor> = None;
        loop {
            let mut q = Query::partition(ALL).limit(100);
            if let Some(c) = after.take() {
                q = q.after(c);
            }
            let page = table.query(q).await.map_err(storage)?;
            for row in page.items {
                out.push(from_row(row)?);
            }
            match page.next {
                Some(c) => after = Some(c),
                None => return Ok(out),
            }
        }
    }

    async fn add(&self, card: &RateCard) -> Result<(), RepoError> {
        let row = to_row(card);
        let Some(operator) = &card.uploaded_by else {
            self.db
                .table::<RateCardRow>()
                .put_if_absent(&row)
                .await
                .map_err(storage)?;
            return Ok(());
        };
        let entry = AuditEntry::new(
            card.uploaded_at,
            Actor::new(&operator.id, &operator.email),
            "spend.rate_card.uploaded",
            &format!("rate_card.{}", row.effective_from),
        )
        .change(
            json!(null),
            json!({
                "id": card.id,
                "effective_from": row.effective_from,
                "markets": card.markets.len(),
            }),
        )
        .reason(card.reason.clone());
        let tx = self
            .audit
            .stage(Transaction::new().put_if_absent(&row), &entry);
        self.db.transact(tx).await.map_err(storage)
    }
}
