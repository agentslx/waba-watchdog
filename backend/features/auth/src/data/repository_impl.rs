//! Repository impls over the tables API.

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Db, Error, Query, Transaction, Version};

use crate::data::datasources::db_datasource::{
    LoginCodeRow, LoginIdentityRow, MfaChallengeRow, PendingLoginRow, RateCounterRow,
    RecoveryCodeRow, RefreshTokenRow, SessionFamilyRow, TotpRow, UserRow, family_key, identity_key,
    login_code_key, pending_login_key, totp_key, user_key,
};
use crate::domain::entities::login_code::LoginCode;
use crate::domain::entities::mfa::{MfaChallenge, RecoveryCode, TotpFactor};
use crate::domain::entities::oidc::PendingLogin;
use crate::domain::entities::session::{RefreshToken, SessionFamily};
use crate::domain::entities::user::{LoginIdentity, UserRecord};
use crate::domain::repositories::{
    ChallengeRepository, CodeRepository, CreateOutcome, PendingLoginRepository, RateLimit,
    RateLimiter, Revision, SessionRepository, StorageError, Stored, TotpRepository, UserRepository,
};
use infra_cipher::{Aad, Cipher};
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
            .get(&user_key(user_id))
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
        attempt_hash: c.attempt_hash.clone(),
        code_hash: c.code_hash.clone(),
        created_at: c.created_at,
        expires_at: c.expires_at,
        attempts: c.attempts,
        used: c.used,
    }
}

impl DbCodes {
    /// Every stored code row of `email` (tests and ops; at most a few per
    /// day because of the request limits).
    pub async fn rows_of(&self, email: &str) -> Result<Vec<LoginCodeRow>, StorageError> {
        Ok(self
            .db
            .table::<LoginCodeRow>()
            .query(Query::partition(email).limit(100))
            .await
            .map_err(storage)?
            .items)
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

    async fn get(
        &self,
        email: &str,
        attempt_hash: &str,
    ) -> Result<Option<Stored<LoginCode>>, StorageError> {
        let found = self
            .db
            .table::<LoginCodeRow>()
            .get_versioned(&login_code_key(email, attempt_hash))
            .await
            .map_err(storage)?;
        Ok(found.map(|v| Stored {
            value: LoginCode {
                email: v.item.email,
                attempt_hash: v.item.attempt_hash,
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
        amr: f.amr.clone(),
    }
}

fn family(r: SessionFamilyRow) -> SessionFamily {
    SessionFamily {
        id: r.family_id,
        user_id: r.user_id,
        created_at: r.created_at,
        expires_at: r.expires_at,
        revoked: r.revoked,
        amr: r.amr,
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
                taken: false,
            })
            .await
            .map(|_| ())
            .map_err(storage)
    }

    /// Marks the row taken with a version condition (the tables API has no
    /// conditional delete): of two parallel callbacks only one wins. The
    /// taken row disappears with its TTL.
    async fn take(&self, state_hash: &str, now: i64) -> Result<Option<PendingLogin>, StorageError> {
        let table = self.db.table::<PendingLoginRow>();
        let Some(found) = table
            .get_versioned(&pending_login_key(state_hash))
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        if found.item.taken {
            return Ok(None);
        }
        let mut row = found.item;
        row.taken = true;
        if !conditional(table.put_if_version(&row, &found.version).await)? {
            return Ok(None);
        }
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

/// TOTP factors; the secret is sealed with `infra-cipher` on write and
/// opened on read (AAD = user id + field), so domain code sees plain bytes.
pub struct DbTotp {
    db: Db,
    cipher: Arc<dyn Cipher>,
}

impl DbTotp {
    pub fn new(db: Db, cipher: Arc<dyn Cipher>) -> Self {
        DbTotp { db, cipher }
    }

    fn aad(user_id: &str) -> Aad {
        Aad::new(&[user_id, "totp_secret"])
    }

    fn row(&self, f: &TotpFactor) -> Result<TotpRow, StorageError> {
        let secret = self
            .cipher
            .seal(&f.secret, &Self::aad(&f.user_id))
            .map_err(|e| StorageError(format!("sealing TOTP secret: {e}")))?;
        Ok(TotpRow {
            user_id: f.user_id.clone(),
            secret,
            enabled: f.enabled,
            created_at: f.created_at,
            enabled_at: f.enabled_at,
            pending_expires_at: f.pending_expires_at,
            last_used_step: f.last_used_step,
            recovery_codes: f
                .recovery_codes
                .iter()
                .map(|c| RecoveryCodeRow {
                    hash: c.hash.clone(),
                    used_at: c.used_at,
                })
                .collect(),
        })
    }

    fn factor(&self, r: TotpRow) -> Result<TotpFactor, StorageError> {
        let secret = self
            .cipher
            .open(&r.secret, &Self::aad(&r.user_id))
            .map_err(|e| StorageError(format!("opening TOTP secret: {e}")))?;
        Ok(TotpFactor {
            user_id: r.user_id,
            secret,
            enabled: r.enabled,
            created_at: r.created_at,
            enabled_at: r.enabled_at,
            pending_expires_at: r.pending_expires_at,
            last_used_step: r.last_used_step,
            recovery_codes: r
                .recovery_codes
                .into_iter()
                .map(|c| RecoveryCode {
                    hash: c.hash,
                    used_at: c.used_at,
                })
                .collect(),
        })
    }
}

#[async_trait]
impl TotpRepository for DbTotp {
    async fn get(&self, user_id: &str) -> Result<Option<Stored<TotpFactor>>, StorageError> {
        let found = self
            .db
            .table::<TotpRow>()
            .get_versioned(&totp_key(user_id))
            .await
            .map_err(storage)?;
        match found {
            Some(v) => Ok(Some(Stored {
                value: self.factor(v.item)?,
                revision: revision(v.version),
            })),
            None => Ok(None),
        }
    }

    async fn is_enabled(&self, user_id: &str) -> Result<bool, StorageError> {
        Ok(self
            .db
            .table::<TotpRow>()
            .get(&totp_key(user_id))
            .await
            .map_err(storage)?
            .is_some_and(|r| r.enabled))
    }

    async fn put_pending(
        &self,
        f: &TotpFactor,
        replacing: Option<&Revision>,
    ) -> Result<bool, StorageError> {
        let table = self.db.table::<TotpRow>();
        let row = self.row(f)?;
        match replacing {
            None => conditional(table.put_if_absent(&row).await),
            Some(r) => conditional(table.put_if_version(&row, version(r)?).await),
        }
    }

    async fn update(&self, f: &TotpFactor, revision: &Revision) -> Result<bool, StorageError> {
        let version = version(revision)?;
        conditional(
            self.db
                .table::<TotpRow>()
                .put_if_version(&self.row(f)?, version)
                .await,
        )
    }

    async fn delete(&self, user_id: &str) -> Result<(), StorageError> {
        self.db
            .table::<TotpRow>()
            .delete(&totp_key(user_id))
            .await
            .map_err(storage)
    }
}

pub struct DbChallenges {
    db: Db,
}

impl DbChallenges {
    pub fn new(db: Db) -> Self {
        DbChallenges { db }
    }
}

fn challenge_row(c: &MfaChallenge) -> MfaChallengeRow {
    MfaChallengeRow {
        token_hash: c.token_hash.clone(),
        user_id: c.user_id.clone(),
        method: c.method.clone(),
        created_at: c.created_at,
        expires_at: c.expires_at,
        attempts: c.attempts,
    }
}

#[async_trait]
impl ChallengeRepository for DbChallenges {
    async fn put(&self, c: &MfaChallenge) -> Result<(), StorageError> {
        self.db
            .table::<MfaChallengeRow>()
            .put(&challenge_row(c))
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn get(&self, token_hash: &str) -> Result<Option<Stored<MfaChallenge>>, StorageError> {
        let found = self
            .db
            .table::<MfaChallengeRow>()
            .get_versioned(&Key::single(token_hash))
            .await
            .map_err(storage)?;
        Ok(found.map(|v| Stored {
            value: MfaChallenge {
                token_hash: v.item.token_hash,
                user_id: v.item.user_id,
                method: v.item.method,
                created_at: v.item.created_at,
                expires_at: v.item.expires_at,
                attempts: v.item.attempts,
            },
            revision: revision(v.version),
        }))
    }

    async fn update(&self, c: &MfaChallenge, revision: &Revision) -> Result<bool, StorageError> {
        let version = version(revision)?;
        conditional(
            self.db
                .table::<MfaChallengeRow>()
                .put_if_version(&challenge_row(c), version)
                .await,
        )
    }

    async fn delete(&self, token_hash: &str) -> Result<(), StorageError> {
        self.db
            .table::<MfaChallengeRow>()
            .delete(&Key::single(token_hash))
            .await
            .map_err(storage)
    }
}
