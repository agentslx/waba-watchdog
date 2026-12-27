//! Admin Discount Codes: create, edit, expire, read. Each write goes to the
//! provider first (source of truth), then the local copy and its audit entry
//! are written together. Reads of one code refresh the copy from the
//! provider; the list shows the copy.

use serde_json::{Value, json};

use crate::domain::entities::discount::{
    Discount, DiscountInput, DiscountRecord, DiscountTerms, DiscountValue, InputError,
    MAX_REASON_LEN,
};
use crate::domain::entities::overrides::Admin;
use crate::domain::repositories::{
    AuditRecord, DiscountPage, DiscountRepository, PageError, PaymentError, PaymentGateway,
    StorageError,
};

#[derive(Debug, thiserror::Error)]
pub enum DiscountError {
    #[error(transparent)]
    Input(#[from] InputError),
    #[error("reason too long")]
    ReasonTooLong,
    #[error("code exists")]
    CodeExists,
    #[error("discount not found")]
    NotFound,
    /// A list cursor this list did not hand out.
    #[error("invalid cursor")]
    InvalidCursor,
    #[error(transparent)]
    Payment(PaymentError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl From<PaymentError> for DiscountError {
    fn from(e: PaymentError) -> Self {
        match e {
            PaymentError::Conflict(_) => DiscountError::CodeExists,
            PaymentError::NotFound => DiscountError::NotFound,
            other => DiscountError::Payment(other),
        }
    }
}

/// Who acts, why, and when.
pub struct AdminAction {
    pub admin: Admin,
    pub reason: Option<String>,
    pub now: i64,
}

impl AdminAction {
    fn reason(&self) -> Result<Option<String>, DiscountError> {
        let reason = self
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
        if reason
            .as_deref()
            .is_some_and(|r| r.chars().count() > MAX_REASON_LEN)
        {
            return Err(DiscountError::ReasonTooLong);
        }
        Ok(reason)
    }

    fn audit(
        &self,
        action: &'static str,
        target: &str,
        before: Value,
        after: Value,
    ) -> Result<AuditRecord, DiscountError> {
        Ok(AuditRecord {
            at: self.now,
            actor: Some(self.admin.clone()),
            action,
            target: target.to_owned(),
            workspace_id: None,
            before,
            after,
            reason: self.reason()?,
        })
    }
}

/// Audit view of terms (also the shape the admin reads).
pub fn terms_json(t: &DiscountTerms) -> Value {
    let (kind, percent, amount_cents, currency) = match &t.value {
        DiscountValue::Percent(p) => ("percentage", json!(p), Value::Null, Value::Null),
        DiscountValue::Flat { cents, currency } => {
            ("flat", Value::Null, json!(cents), json!(currency))
        }
    };
    json!({
        "code": t.code,
        "description": t.description,
        "kind": kind,
        "percent": percent,
        "amount_cents": amount_cents,
        "currency": currency,
        "plans": t.plans.iter().map(|p| json!({"plan": p.plan, "cycle": p.cycle})).collect::<Vec<_>>(),
        "expires_at": t.expires_at,
        "usage_limit": t.usage_limit,
        "recur": t.recur,
        "recurring_intervals": t.recurring_intervals,
        "regions_note": t.regions_note,
    })
}

fn target(d: &Discount) -> String {
    format!("discount.{}", d.terms.code.as_deref().unwrap_or(&d.id))
}

pub async fn create_discount(
    input: DiscountInput,
    by: &AdminAction,
    gateway: &dyn PaymentGateway,
    repo: &dyn DiscountRepository,
) -> Result<DiscountRecord, DiscountError> {
    let terms = input.into_terms(by.now, 0)?;
    by.reason()?;
    let code = terms.code.as_deref().unwrap_or_default();
    if gateway.find_discount(code).await?.is_some() {
        return Err(DiscountError::CodeExists);
    }
    let discount = gateway.create_discount(&terms).await?;
    let audit = by.audit(
        "billing.discount.created",
        &target(&discount),
        Value::Null,
        terms_json(&discount.terms),
    )?;
    let record = DiscountRecord {
        discount,
        created_by: Some(by.admin.clone()),
    };
    repo.save(&record, Some(audit)).await?;
    Ok(record)
}

async fn created_by(
    repo: &dyn DiscountRepository,
    id: &str,
) -> Result<Option<Admin>, StorageError> {
    Ok(repo.get(id).await?.and_then(|r| r.created_by))
}

pub async fn update_discount(
    id: &str,
    input: DiscountInput,
    by: &AdminAction,
    gateway: &dyn PaymentGateway,
    repo: &dyn DiscountRepository,
) -> Result<DiscountRecord, DiscountError> {
    let current = gateway
        .get_discount(id)
        .await?
        .ok_or(DiscountError::NotFound)?;
    let terms = input.into_terms(by.now, current.times_used)?;
    by.reason()?;
    let code = terms.code.as_deref().unwrap_or_default();
    if let Some(other) = gateway.find_discount(code).await?
        && other.id != current.id
    {
        return Err(DiscountError::CodeExists);
    }
    let updated = gateway.update_discount(id, &terms).await?;
    let audit = by.audit(
        "billing.discount.updated",
        &target(&updated),
        terms_json(&current.terms),
        terms_json(&updated.terms),
    )?;
    let record = DiscountRecord {
        discount: updated,
        created_by: created_by(repo, id).await?,
    };
    repo.save(&record, Some(audit)).await?;
    Ok(record)
}

/// Makes the code unusable at once. Expiring an expired code changes
/// nothing (no audit entry).
pub async fn expire_discount(
    id: &str,
    by: &AdminAction,
    gateway: &dyn PaymentGateway,
    repo: &dyn DiscountRepository,
) -> Result<DiscountRecord, DiscountError> {
    let current = gateway
        .get_discount(id)
        .await?
        .ok_or(DiscountError::NotFound)?;
    by.reason()?;
    let (discount, audit) = if current.archived {
        (current, None)
    } else {
        let archived = gateway.archive_discount(id).await?;
        let audit = by.audit(
            "billing.discount.expired",
            &target(&archived),
            json!({"status": current.status(by.now).as_str()}),
            json!({"status": "expired"}),
        )?;
        (archived, Some(audit))
    };
    let record = DiscountRecord {
        discount,
        created_by: created_by(repo, id).await?,
    };
    repo.save(&record, audit).await?;
    Ok(record)
}

/// One code as the provider has it now; refreshes the local copy.
pub async fn discount_detail(
    id: &str,
    gateway: &dyn PaymentGateway,
    repo: &dyn DiscountRepository,
) -> Result<DiscountRecord, DiscountError> {
    let stored = repo.get(id).await?;
    let discount = match gateway.get_discount(id).await? {
        Some(d) => d,
        None => return Err(DiscountError::NotFound),
    };
    let record = DiscountRecord {
        discount,
        created_by: stored.as_ref().and_then(|r| r.created_by.clone()),
    };
    if stored.as_ref() != Some(&record) {
        repo.save(&record, None).await?;
    }
    Ok(record)
}

pub async fn list_discounts(
    limit: usize,
    cursor: Option<&str>,
    repo: &dyn DiscountRepository,
) -> Result<DiscountPage, DiscountError> {
    repo.list(limit, cursor).await.map_err(|e| match e {
        PageError::InvalidCursor => DiscountError::InvalidCursor,
        PageError::Storage(e) => DiscountError::Storage(e),
    })
}
