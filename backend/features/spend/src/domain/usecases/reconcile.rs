//! Daily reconcile (ticket 31): Estimated Spend day counters vs stored
//! Meta-Reported Spend per day and currency. Pure.

use std::collections::BTreeMap;

use crate::domain::entities::meta_spend::MetaReportedDay;
use crate::domain::repositories::DayTotal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconcileState {
    /// Both sides have cost and currency matches.
    Compared,
    /// No Meta pricing_analytics row for the day.
    NoMetaData,
    /// Meta returned volume but no cost (e.g. Solution Partner credit line).
    CostNotReturned,
}

impl ReconcileState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compared => "compared",
            Self::NoMetaData => "no_meta_data",
            Self::CostNotReturned => "cost_not_returned",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaTotal {
    pub volume: i64,
    pub cost_micros: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReconcileDay {
    pub date: String,
    pub currency: String,
    pub state: ReconcileState,
    pub estimated: Option<DayTotal>,
    pub meta: Option<MetaTotal>,
    /// `estimated.micros / meta.cost_micros` when Meta returned cost.
    pub accuracy: Option<f64>,
    /// `estimated.micros - meta.cost_micros` when both costs are present.
    pub gap_micros: Option<i64>,
    /// `estimated.messages - meta.volume` when both sides have volume.
    pub volume_gap: Option<i64>,
}

#[derive(Default)]
struct MetaBucket {
    rows: usize,
    volume: i64,
    cost_micros: Option<i64>,
}

/// Joins the Workspace's Estimated Spend day totals with Meta-Reported
/// Spend rows per `(date, currency)`, newest keys last (BTreeMap order).
pub fn reconcile_days(estimated: &[DayTotal], meta: &[MetaReportedDay]) -> Vec<ReconcileDay> {
    let mut keys: BTreeMap<(String, String), (Option<DayTotal>, Option<MetaBucket>)> =
        BTreeMap::new();
    for row in estimated {
        keys.entry((row.date.clone(), row.currency.clone()))
            .or_default()
            .0 = Some(row.clone());
    }
    for row in meta {
        let bucket = keys
            .entry((row.date.clone(), row.currency.clone()))
            .or_default()
            .1
            .get_or_insert_with(MetaBucket::default);
        bucket.rows += 1;
        bucket.volume += row.volume;
        bucket.cost_micros = match (bucket.cost_micros, row.cost_micros) {
            (_, None) if bucket.rows == 1 => None,
            (None, Some(_)) if bucket.rows == 1 => row.cost_micros,
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
    }
    keys.into_iter()
        .map(|((date, currency), (estimated, meta))| {
            let meta_total = meta.map(|b| MetaTotal {
                volume: b.volume,
                cost_micros: b.cost_micros,
            });
            let state = match &meta_total {
                None => ReconcileState::NoMetaData,
                Some(m) if m.cost_micros.is_none() => ReconcileState::CostNotReturned,
                Some(_) => ReconcileState::Compared,
            };
            let (accuracy, gap_micros) = match (&state, &estimated, &meta_total) {
                (ReconcileState::Compared, Some(est), Some(meta)) => {
                    let cost = meta.cost_micros.expect("compared has cost");
                    let gap = est.micros - cost;
                    let accuracy = if cost > 0 {
                        Some(est.micros as f64 / cost as f64)
                    } else if est.micros == 0 {
                        Some(1.0)
                    } else {
                        None
                    };
                    (accuracy, Some(gap))
                }
                _ => (None, None),
            };
            let volume_gap = match (&estimated, &meta_total) {
                (Some(est), Some(meta)) => Some(est.messages - meta.volume),
                _ => None,
            };
            ReconcileDay {
                date,
                currency,
                state,
                estimated,
                meta: meta_total,
                accuracy,
                gap_micros,
                volume_gap,
            }
        })
        .collect()
}
