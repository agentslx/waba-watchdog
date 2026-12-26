//! Repository impls over the tables API.

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Db, Error, Query, Transaction, Version};

use crate::data::datasources::db_datasource::{
    LoginCodeRow, LoginIdentityRow, RateCounterRow, RefreshTokenRow, SessionFamilyRow, UserRow,
    family_key, identity_key,
};
use crate::domain::entities::login_code::LoginCode;
use crate::domain::entities::session::{RefreshToken, SessionFamily};
use crate::domain::entities::user::{LoginIdentity, UserRecord};
use crate::domain::repositories::{
    CodeRepository, CreateOutcome, RateLimit, RateLimiter, Revision, SessionRepository,
    StorageError, Stored, UserRepository,
};
use infra_db::Key;

fn storage(e: Error) -> StorageError {
    StorageError(e.to_string())
}

fn revision(v: Version) -> Revision {
    Revision(Arc::new(v))
}

fn version(r: &Revision) -> Result<&Version, StorageError> {
    r.0.downcast_ref::<Version>()
        .ok_or_else(|| StorageError("foreign revision".to_owned()))
}

/// `Ok(false)` when the version moved (lost race).
fn conditional<T>(r: Result<T, Error>) -> Result<bool, StorageError> {
    match r {
        Ok(_) => Ok(true),
        Err(Error::ConditionFailed) => Ok(false),
        Err(e) => Err(storage(e)),
    }
}

pub struct DbUsers {
    db: Db,
}

impl DbUsers {
    pub fn new(db: Db) -> Self {
        DbUsers { db }
    }
}

fn user_row(u: &UserRecord) -> UserRow {
    UserRow {
        user_id: u.id.clone(),
        email: u.email.clone(),
        roles: u.roles.clone(),
        created_at: u.created_at,
    }
}

fn user_record(r: UserRow) -> UserRecord {
    UserRecord {
        id: r.user_id,
        email: r.email,
        roles: r.roles,
        created_at: r.created_at,
    }
}

#[async_trait]
impl UserRepository for DbUsers {
    async fn by_identity(
        &self,
        method: &str,
        subject: &str,
    ) -> Result<Option<UserRecord>, StorageError> {
        let identity = self
            .db
            .table::<LoginIdentityRow>()
            .get(&identity_key(method, subject))
            .await
            .map_err(storage)?;
        match identity {
            Some(i) => self.get(&i.user_id).await,
            None => Ok(None),
        }
    }

    async fn get(&self, user_id: &str) -> Result<Option<UserRecord>, StorageError> {
        Ok(self
            .db
            .table::<UserRow>()
            .get(&Key::single(user_id))
            .await
            .map_err(storage)?
            .map(user_record))
    }

    async fn create(
        &self,
        user: &UserRecord,
        identity: &LoginIdentity,
    ) -> Result<CreateOutcome, StorageError> {
        let identity = LoginIdentityRow {
            method: identity.method.clone(),
            subject: identity.subject.clone(),
            user_id: identity.user_id.clone(),
            created_at: identity.created_at,
        };
        let tx = Transaction::new()
            .put_if_absent(&user_row(user))
            .put_if_absent(&identity);
        match self.db.transact(tx).await {
            Ok(()) => Ok(CreateOutcome::Created),
            Err(Error::ConditionFailed) => Ok(CreateOutcome::AlreadyExists),
            Err(e) => Err(storage(e)),
        }
    }

    async fn save(&self, user: &UserRecord) -> Result<(), StorageError> {
        self.db
            .table::<UserRow>()
            .put(&user_row(user))
            .await
            .map(|_| ())
            .map_err(storage)
    }
}

pub struct DbCodes {
    db: Db,
}

impl DbCodes {
    pub fn new(db: Db) -> Self {
        DbCodes { db }
    }
}

fn code_row(c: &LoginCode) -> LoginCodeRow {
    LoginCodeRow {
        email: c.email.clone(),
        code_hash: c.code_hash.clone(),
        created_at: c.created_at,
        expires_at: c.expires_at,
        attempts: c.attempts,
        used: c.used,
    }
}

#[async_trait]
impl CodeRepository for DbCodes {
    async fn put(&self, code: &LoginCode) -> Result<(), StorageError> {
        self.db
            .table::<LoginCodeRow>()
            .put(&code_row(code))
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn get(&self, email: &str) -> Result<Option<Stored<LoginCode>>, StorageError> {
        let found = self
            .db
            .table::<LoginCodeRow>()
            .get_versioned(&Key::single(email))
            .await
            .map_err(storage)?;
        Ok(found.map(|v| Stored {
            value: LoginCode {
                email: v.item.email,
                code_hash: v.item.code_hash,
                created_at: v.item.created_at,
                expires_at: v.item.expires_at,
                attempts: v.item.attempts,
                used: v.item.used,
            },
            revision: revision(v.version),
        }))
    }

    async fn update(&self, code: &LoginCode, revision: &Revision) -> Result<bool, StorageError> {
        let version = version(revision)?;
        conditional(
            self.db
                .table::<LoginCodeRow>()
                .put_if_version(&code_row(code), version)
                .await,
        )
    }
}

pub struct DbSessions {
    db: Db,
}

impl DbSessions {
    pub fn new(db: Db) -> Self {
        DbSessions { db }
    }
}

fn family_row(f: &SessionFamily) -> SessionFamilyRow {
    SessionFamilyRow {
        user_id: f.user_id.clone(),
        family_id: f.id.clone(),
        created_at: f.created_at,
        expires_at: f.expires_at,
        revoked: f.revoked,
    }
}

fn family(r: SessionFamilyRow) -> SessionFamily {
    SessionFamily {
        id: r.family_id,
        user_id: r.user_id,
        created_at: r.created_at,
        expires_at: r.expires_at,
        revoked: r.revoked,
    }
}

fn token_row(t: &RefreshToken) -> RefreshTokenRow {
    RefreshTokenRow {
        token_hash: t.hash.clone(),
        family_id: t.family_id.clone(),
        user_id: t.user_id.clone(),
        created_at: t.created_at,
        expires_at: t.expires_at,
        used: t.used,
    }
}

#[async_trait]
impl SessionRepository for DbSessions {
    async fn put_family(&self, f: &SessionFamily) -> Result<(), StorageError> {
        self.db
            .table::<SessionFamilyRow>()
            .put(&family_row(f))
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn family(
        &self,
        user_id: &str,
        family_id: &str,
    ) -> Result<Option<SessionFamily>, StorageError> {
        Ok(self
            .db
            .table::<SessionFamilyRow>()
            .get(&family_key(user_id, family_id))
            .await
            .map_err(storage)?
            .map(family))
    }

    async fn families(&self, user_id: &str) -> Result<Vec<SessionFamily>, StorageError> {
        let table = self.db.table::<SessionFamilyRow>();
        let mut out = Vec::new();
        let mut query = Query::partition(user_id).limit(100);
        loop {
            let page = table.query(query.clone()).await.map_err(storage)?;
            out.extend(page.items.into_iter().map(family));
            match page.next {
                Some(cursor) => query = Query::partition(user_id).limit(100).after(cursor),
                None => return Ok(out),
            }
        }
    }

    async fn put_token(&self, t: &RefreshToken) -> Result<(), StorageError> {
        self.db
            .table::<RefreshTokenRow>()
            .put(&token_row(t))
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn token(&self, hash: &str) -> Result<Option<Stored<RefreshToken>>, StorageError> {
        let found = self
            .db
            .table::<RefreshTokenRow>()
            .get_versioned(&Key::single(hash))
            .await
            .map_err(storage)?;
        Ok(found.map(|v| Stored {
            value: RefreshToken {
                hash: v.item.token_hash,
                family_id: v.item.family_id,
                user_id: v.item.user_id,
                created_at: v.item.created_at,
                expires_at: v.item.expires_at,
                used: v.item.used,
            },
            revision: revision(v.version),
        }))
    }

    async fn update_token(
        &self,
        t: &RefreshToken,
        revision: &Revision,
    ) -> Result<bool, StorageError> {
        let version = version(revision)?;
        conditional(
            self.db
                .table::<RefreshTokenRow>()
                .put_if_version(&token_row(t), version)
                .await,
        )
    }
}

/// Fixed windows aligned to `window_secs`, counted with an atomic add.
pub struct DbRateLimiter {
    db: Db,
}

impl DbRateLimiter {
    pub fn new(db: Db) -> Self {
        DbRateLimiter { db }
    }
}

#[async_trait]
impl RateLimiter for DbRateLimiter {
    async fn hit(
        &self,
        limit: &RateLimit,
        subject: &str,
        now: i64,
    ) -> Result<Option<i64>, StorageError> {
        let window_start = now - now.rem_euclid(limit.window_secs);
        let seed = RateCounterRow {
            counter: format!("{}:{subject}", limit.bucket),
            window_start,
            window_end: window_start + limit.window_secs,
            count: 0,
        };
        let row = self
            .db
            .table::<RateCounterRow>()
            .add(&seed, "count", 1)
            .await
            .map_err(storage)?;
        Ok((row.count > limit.max).then(|| (row.window_end - now).max(1)))
    }
}
