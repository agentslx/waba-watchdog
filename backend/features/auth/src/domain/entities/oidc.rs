//! Sign-in with an OIDC provider (Google first; more by config). The
//! provider's verified email links to our user (CONTEXT.md: Login Identity).

/// A pending provider sign-in lives this long (start -> callback).
pub const PENDING_LOGIN_TTL_SECS: i64 = 600;

/// What `start` stores server-side, keyed by the hash of `state`. Single use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingLogin {
    /// Hash of the `state` parameter (the raw value is only in the URL and
    /// the browser-binding cookie).
    pub state_hash: String,
    /// Provider name = Login Identity method (`google`).
    pub provider: String,
    pub nonce: String,
    pub pkce_verifier: String,
    /// Allow-listed app or admin URL to land on afterwards.
    pub return_to: String,
    pub created_at: i64,
    pub expires_at: i64,
}

/// Redirect to the provider: URL plus the secrets to keep for the callback.
#[derive(Debug, Clone)]
pub struct AuthorizationRequest {
    pub url: String,
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
}

/// Claims of a validated ID token (signature, iss, aud, exp, nonce checked).
#[derive(Debug, Clone)]
pub struct ProviderIdentity {
    /// Provider's stable user id (`sub`).
    pub subject: String,
    pub email: Option<String>,
    /// `email_verified` claim; missing = false.
    pub email_verified: bool,
}

/// True when `url` is an absolute URL on one of `allowed_origins` (exact
/// scheme + host + port, then a path, query or fragment), so the callback
/// never redirects anywhere else (no open redirect).
pub fn is_allowed_return_url(url: &str, allowed_origins: &[String]) -> bool {
    if url.len() > 2048
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return false;
    }
    allowed_origins.iter().any(|origin| {
        url.strip_prefix(origin.as_str()).is_some_and(|rest| {
            (rest.is_empty() || rest.starts_with(['/', '?', '#'])) && !rest.starts_with("//")
        })
    })
}

/// `url` with `auth_error=<code>` added to the query (before any fragment).
pub fn with_error(url: &str, code: &str) -> String {
    with_param(url, "auth_error", code)
}

/// `url` with `<name>=<value>` added to the query (before any fragment).
/// `name` and `value` are fixed ASCII codes (no escaping needed).
pub fn with_param(url: &str, name: &str, value: &str) -> String {
    let (base, fragment) = match url.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (url, None),
    };
    let sep = if base.contains('?') { '&' } else { '?' };
    let mut out = format!("{base}{sep}{name}={value}");
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}
