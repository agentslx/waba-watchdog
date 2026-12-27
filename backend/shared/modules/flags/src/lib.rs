//! Feature flags: boolean switches from a declared catalog
//! (`shared_entities::flags::FlagDef`; the product list is
//! `shared_entities::flag_catalog::CATALOG`), overridden globally and per
//! Workspace. Effective value: Workspace override > global override >
//! catalog default (`shared_entities::flags::effective`).
//!
//! - [`Flags`]: the reader any domain holds (one per Lambda, cold start).
//!   Values are cached in-process for [`DEFAULT_TTL`], so a toggle reaches
//!   every Lambda within that time. A name not in the catalog is off. A
//!   read error gives the catalog default, but a costly (LLM) flag is then
//!   off (`shared_entities::flags::on_read_error`, logged).
//! - [`FlagStore`]: writes and lists stored overrides (admin portal). It
//!   checks the name shape only; the catalog check is the caller's.
//!
//! Storage: table `feature_flag` over the tables API (ADR-0002), key
//! `<name>` / `<"global" | workspace id>`, index `flags_all` (one partition)
//! to list every setting. Reads are two gets by key. The module owns the
//! table; nobody else declares it.
//!
//! ```ignore
//! let flags = infra_flags::Flags::new(db.clone(), flag_catalog::CATALOG); // composition root
//! if flags.enabled(flag_catalog::LINT_RULES, Some(workspace_id)).await { .. }
//! ```

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use infra_db::{Db, Entity, Index, Key, Query, Transaction};
use serde::{Deserialize, Serialize};
use shared_entities::flags::{FlagDef, FlagScope, Lookup, effective, on_read_error};

pub use shared_entities::flags::valid_name;

/// How long a reader trusts a cached value.
pub const DEFAULT_TTL: Duration = Duration::from_secs(30);
pub const FLAGS_ALL: Index = Index::new("flags_all");
const ALL: &str = "all";
const GLOBAL: &str = "global";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid flag name {0:?}")]
    InvalidName(String),
    #[error("invalid scope")]
    InvalidScope,
    #[error("storage error: {0}")]
    Storage(#[from] infra_db::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    Global,
    Workspace(String),
}

impl Scope {
    fn as_key(&self) -> &str {
        match self {
            Scope::Global => GLOBAL,
            Scope::Workspace(ws) => ws,
        }
    }

    fn from_key(k: &str) -> Self {
        if k == GLOBAL {
            Scope::Global
        } else {
            Scope::Workspace(k.to_owned())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagSetting {
    pub name: String,
    pub scope: Scope,
    pub enabled: bool,
    /// Unix seconds.
    pub updated_at: i64,
    /// User id of the admin who set it.
    pub updated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlagRow {
    pub name: String,
    pub scope: String,
    pub enabled: bool,
    pub updated_at: i64,
    pub updated_by: String,
}

impl Entity for FlagRow {
    const TABLE: &'static str = "feature_flag";
    const INDEXES: &'static [Index] = &[FLAGS_ALL];
    fn key(&self) -> Key {
        Key::new(&self.name, &self.scope)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        // `#` cannot occur in a valid name, so this sorts by name, then scope.
        (*index == FLAGS_ALL).then(|| Key::new(ALL, format!("{}#{}", self.name, self.scope)))
    }
}

fn setting(r: FlagRow) -> FlagSetting {
    FlagSetting {
        scope: Scope::from_key(&r.scope),
        name: r.name,
        enabled: r.enabled,
        updated_at: r.updated_at,
        updated_by: r.updated_by,
    }
}

fn check(name: &str, scope: &Scope) -> Result<(), Error> {
    if !valid_name(name) {
        return Err(Error::InvalidName(name.to_owned()));
    }
    if let Scope::Workspace(ws) = scope
        && (ws.is_empty() || ws == GLOBAL || ws.contains('#'))
    {
        return Err(Error::InvalidScope);
    }
    Ok(())
}

/// A flag write added to a transaction ([`FlagStore::stage_set`]).
pub struct StagedSet {
    /// Commit with `Db::transact`.
    pub tx: Transaction,
    /// The value before the change.
    pub before: Option<bool>,
}

#[derive(Clone)]
pub struct FlagStore {
    db: Db,
}

impl FlagStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn get(&self, name: &str, scope: &Scope) -> Result<Option<bool>, Error> {
        Ok(self
            .db
            .table::<FlagRow>()
            .get(&Key::new(name, scope.as_key()))
            .await?
            .map(|r| r.enabled))
    }

    /// Sets (`Some`) or clears (`None`) the value of `name` in `scope`.
    /// Returns the value before.
    pub async fn set(
        &self,
        name: &str,
        scope: &Scope,
        enabled: Option<bool>,
        now: i64,
        by: &str,
    ) -> Result<Option<bool>, Error> {
        check(name, scope)?;
        let before = self.get(name, scope).await?;
        let table = self.db.table::<FlagRow>();
        match enabled {
            Some(enabled) => {
                table
                    .put(&FlagRow {
                        name: name.to_owned(),
                        scope: scope.as_key().to_owned(),
                        enabled,
                        updated_at: now,
                        updated_by: by.to_owned(),
                    })
                    .await?;
            }
            None => table.delete(&Key::new(name, scope.as_key())).await?,
        }
        Ok(before)
    }

    /// Like [`FlagStore::set`], but adds the write to `tx` (e.g. next to an
    /// audit entry, `AuditLog::stage`), so it happens only if the whole
    /// transaction does. A set is conditional on the value read here, so a
    /// parallel write fails the commit (`ConditionFailed`) instead of
    /// leaving a stale `before`. Clearing an unset value stages nothing.
    pub async fn stage_set(
        &self,
        tx: Transaction,
        name: &str,
        scope: &Scope,
        enabled: Option<bool>,
        now: i64,
        by: &str,
    ) -> Result<StagedSet, Error> {
        check(name, scope)?;
        let key = Key::new(name, scope.as_key());
        let current = self.db.table::<FlagRow>().get_versioned(&key).await?;
        let before = current.as_ref().map(|c| c.item.enabled);
        let tx = match (enabled, current) {
            (Some(enabled), current) => {
                let row = FlagRow {
                    name: name.to_owned(),
                    scope: scope.as_key().to_owned(),
                    enabled,
                    updated_at: now,
                    updated_by: by.to_owned(),
                };
                match current {
                    Some(c) => tx.put_if_version(&row, &c.version),
                    None => tx.put_if_absent(&row),
                }
            }
            (None, Some(_)) => tx.delete::<FlagRow>(&key),
            (None, None) => tx,
        };
        Ok(StagedSet { tx, before })
    }

    /// Every setting, by name then scope (global first).
    pub async fn list(&self) -> Result<Vec<FlagSetting>, Error> {
        let table = self.db.table::<FlagRow>();
        let mut out = Vec::new();
        let mut cursor = None;
        loop {
            let mut q = Query::index(FLAGS_ALL, ALL).limit(100);
            if let Some(c) = cursor.take() {
                q = q.after(c);
            }
            let page = table.query(q).await?;
            out.extend(page.items.into_iter().map(setting));
            match page.next {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        out.sort_by(|a, b| (&a.name, &a.scope).cmp(&(&b.name, &b.scope)));
        Ok(out)
    }
}

type CacheKey = (String, String);

/// Cached flag reader for any domain.
pub struct Flags {
    store: FlagStore,
    catalog: &'static [FlagDef],
    ttl: Duration,
    cache: Mutex<HashMap<CacheKey, (Instant, Option<bool>)>>,
}

impl Flags {
    pub fn new(db: Db, catalog: &'static [FlagDef]) -> Self {
        Self {
            store: FlagStore::new(db),
            catalog,
            ttl: DEFAULT_TTL,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Cache time (`Duration::ZERO`: always read).
    pub fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn catalog(&self) -> &'static [FlagDef] {
        self.catalog
    }

    /// Whether `name` is on for `workspace_id` (or globally when `None`).
    /// Not in the catalog: off. A read error at any scope answers
    /// `on_read_error` (the default; costly = off), never the other scope.
    pub async fn enabled(&self, name: &str, workspace_id: Option<&str>) -> bool {
        match Lookup::of(self.catalog, name) {
            Lookup::Known(def) => self.resolve(def, workspace_id).await,
            Lookup::Unknown => {
                tracing::warn!(flag = name, "feature flag not in the catalog: off");
                false
            }
        }
    }

    /// Every catalog flag with its effective value, in catalog order.
    pub async fn all(&self, workspace_id: Option<&str>) -> Vec<(&'static FlagDef, bool)> {
        let mut out = Vec::with_capacity(self.catalog.len());
        for def in self.catalog {
            out.push((def, self.resolve(def, workspace_id).await));
        }
        out
    }

    async fn resolve(&self, def: &FlagDef, workspace_id: Option<&str>) -> bool {
        let answer = async {
            let workspace = match workspace_id {
                Some(ws) if def.scope == FlagScope::Workspace => {
                    self.value(def.name, &Scope::Workspace(ws.to_owned()))
                        .await?
                }
                _ => None,
            };
            // The Workspace value wins: no global read when it is set.
            let global = match workspace {
                Some(_) => None,
                None => self.value(def.name, &Scope::Global).await?,
            };
            Ok::<_, Error>(effective(def, global, workspace))
        };
        match answer.await {
            Ok(v) => v,
            Err(e) => {
                let v = on_read_error(def);
                tracing::warn!(flag = def.name, value = v, error = %e, "feature flag read failed: fallback");
                v
            }
        }
    }

    /// `Ok(None)` = not set at this scope.
    async fn value(&self, name: &str, scope: &Scope) -> Result<Option<bool>, Error> {
        let key = (name.to_owned(), scope.as_key().to_owned());
        // A poisoned lock only skips the cache; the store is still read.
        if !self.ttl.is_zero()
            && let Some((at, v)) = self.cache.lock().ok().and_then(|c| c.get(&key).copied())
            && at.elapsed() < self.ttl
        {
            return Ok(v);
        }
        let v = self.store.get(name, scope).await?;
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(key, (Instant::now(), v));
        }
        Ok(v)
    }
}
