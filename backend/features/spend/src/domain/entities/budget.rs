//! Daily Budget of a Workspace or one WABA (ticket 32).
//!
//! A Workspace has at most one Business-wide daily Budget and one optional
//! daily Budget per WABA. The Workspace Budget caps the total Workspace
//! spend; a WABA Budget additionally caps that WABA's own spend. Amounts
//! are micros of the Workspace Currency.

use shared_entities::budget::BudgetScope;

/// Largest accepted daily Budget (1 billion major units in micros).
pub const MAX_BUDGET_MICROS: i64 = 1_000_000_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    pub workspace_id: String,
    pub scope: BudgetScope,
    /// Set for `scope = waba`.
    pub waba_id: Option<String>,
    pub amount_micros: i64,
    pub updated_at: i64,
    pub updated_by: String,
}

impl Budget {
    /// WABA id `Some` for a WABA Budget, `None` for the Workspace Budget.
    pub fn scope_key(&self) -> Option<&str> {
        self.waba_id.as_deref()
    }
}
