//! Repository impls over the tables API.

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Db, Error, Query, Transaction, Version};

use crate::data::datasources::db_datasource::{
    LoginCodeRow, LoginIdentityRow, PendingLoginRow, RateCounterRow, RefreshTokenRow,
    SessionFamilyRow, UserRow, family_key, identity_key,
};
use crate::domain::entities::login_code::LoginCode;
use crate::domain::entities::oidc::PendingLogin;
use crate::domain::entities::session::{RefreshToken, SessionFamily};
use crate::domain::entities::user::{LoginIdentity, UserRecord};
use crate::domain::repositories::{
    CodeRepository, CreateOutcome, PendingLoginRepository, RateLimit, RateLimiter, Revision,
    SessionRepository, StorageError, Stored, UserRepository,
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

fn identity_row(i: &LoginIdentity) -> LoginIdentityRow {
    LoginIdentityRow {
        method: i.method.clone(),
        subject: i.subject.clone(),
        user_id: i.user_id.clone(),
        created_at: i.created_at,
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
        identities: &[LoginIdentity],
    ) -> Result<CreateOutcome, StorageError> {
        let mut tx = Transaction::new().put_if_absent(&user_row(user));
        for identity in identities {
            tx = tx.put_if_absent(&identity_row(identity));
        }
        match self.db.transact(tx).await {
            Ok(()) => Ok(CreateOutcome::Created),
            Err(Error::ConditionFailed) => Ok(CreateOutcome::AlreadyExists),
            Err(e) => Err(storage(e)),
        }
    }

    async fn link(&self, identity: &LoginIdentity) -> Result<CreateOutcome, StorageError> {
        match self
            .db
            .table::<LoginIdentityRow>()
            .put_if_absent(&identity_row(identity))
            .await
        {
            Ok(_) => Ok(CreateOutcome::Created),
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
        used_at: t.used_at,
        successor: t.successor.clone(),
        grace_uses: t.grace_uses,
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
                used_at: v.item.used_at,
                successor: v.item.successor,
                grace_uses: v.item.grace_uses,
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

pub struct DbPendingLogins {
    db: Db,
}

impl DbPendingLogins {
    pub fn new(db: Db) -> Self {
        DbPendingLogins { db }
    }
}

#[async_trait]
impl PendingLoginRepository for DbPendingLogins {
    async fn put(&self, l: &PendingLogin) -> Result<(), StorageError> {
        self.db
            .table::<PendingLoginRow>()
            .put(&PendingLoginRow {
                state_hash: l.state_hash.clone(),
                provider: l.provider.clone(),
                nonce: l.nonce.clone(),
                pkce_verifier: l.pkce_verifier.clone(),
                return_to: l.return_to.clone(),
                created_at: l.created_at,
                expires_at: l.expires_at,
            })
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn take(&self, state_hash: &str, now: i64) -> Result<Option<PendingLogin>, StorageError> {
        let table = self.db.table::<PendingLoginRow>();
        let key = Key::single(state_hash);
        let Some(row) = table.get(&key).await.map_err(storage)? else {
            return Ok(None);
        };
        table.delete(&key).await.map_err(storage)?;
        Ok((now < row.expires_at).then_some(PendingLogin {
            state_hash: row.state_hash,
            provider: row.provider,
            nonce: row.nonce,
            pkce_verifier: row.pkce_verifier,
            return_to: row.return_to,
            created_at: row.created_at,
            expires_at: row.expires_at,
        }))
    }
}
