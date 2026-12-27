//! OIDC provider over the `openidconnect` crate (well-tested; we write no
//! token validation ourselves).
//!
//! - Discovery document + JWKS fetched once and cached for an hour
//!   ([`METADATA_TTL_SECS`]); a signature failure drops the cache so a
//!   rotated provider key is picked up on the next sign-in.
//! - HTTP: the shared `infra_http` client (rustls, redirects off against SSRF, 10 s timeout).
//! - ID token checks (by the crate): signature against the JWKS, `iss`,
//!   `aud` (our client id, no untrusted extra audiences), `exp` and `iat`
//!   against the injected clock, `nonce`; plus `at_hash` when present.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use openidconnect::core::{
    CoreAuthenticationFlow, CoreClient, CoreErrorResponseType, CoreProviderMetadata,
};
use openidconnect::{
    AccessTokenHash, AsyncHttpClient, AuthorizationCode, ClaimsVerificationError, ClientId,
    ClientSecret, CsrfToken, HttpRequest, HttpResponse, IssuerUrl, Nonce, OAuth2TokenResponse,
    PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, RequestTokenError, Scope,
    StandardErrorResponse, TokenResponse,
};

use crate::domain::entities::oidc::{AuthorizationRequest, ProviderIdentity};
use crate::domain::repositories::{IdentityProvider, ProviderError, Providers};

/// How long discovery + JWKS are reused.
pub const METADATA_TTL_SECS: i64 = 3600;
/// Tolerated clock skew for `iat` in the future.
const IAT_SKEW_SECS: i64 = 300;

/// One provider from config: name (= Login Identity method), issuer,
/// client id, client secret (from infra-secrets).
#[derive(Clone)]
pub struct OidcProviderConfig {
    pub name: String,
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for OidcProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OidcProviderConfig")
            .field("name", &self.name)
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// reqwest as the crate's HTTP client.
#[derive(Clone)]
pub struct OidcHttp(reqwest::Client);

impl OidcHttp {
    /// `client`: the Lambda's shared client (`infra_http::client`: redirects
    /// off, which the OIDC flow needs against SSRF).
    pub fn new(client: reqwest::Client) -> Self {
        OidcHttp(client)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct HttpError(String);

impl<'c> AsyncHttpClient<'c> for OidcHttp {
    type Error = HttpError;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, HttpError>> + Send + 'c>>;

    fn call(&'c self, request: HttpRequest) -> Self::Future {
        Box::pin(async move {
            let request: reqwest::Request = request
                .try_into()
                .map_err(|e: reqwest::Error| HttpError(e.to_string()))?;
            let res = self
                .0
                .execute(request)
                .await
                .map_err(|e| HttpError(e.without_url().to_string()))?;
            let mut builder = openidconnect::http::Response::builder().status(res.status());
            for (name, value) in res.headers() {
                builder = builder.header(name, value);
            }
            let body = res
                .bytes()
                .await
                .map_err(|e| HttpError(e.without_url().to_string()))?;
            builder
                .body(body.to_vec())
                .map_err(|e| HttpError(e.to_string()))
        })
    }
}

struct Cached {
    metadata: CoreProviderMetadata,
    fetched_at: i64,
}

pub struct OidcProvider {
    config: OidcProviderConfig,
    redirect_uri: RedirectUrl,
    http: OidcHttp,
    cache: RwLock<Option<Arc<Cached>>>,
}

/// Builds every configured provider (`Infra::from_config`, tests). A bad
/// issuer or public URL fails here, at cold start.
pub fn providers(
    configs: Vec<OidcProviderConfig>,
    public_url: &str,
    http: reqwest::Client,
) -> Result<Providers, String> {
    let http = OidcHttp::new(http);
    let mut out = BTreeMap::new();
    for config in configs {
        let name = config.name.clone();
        let provider = OidcProvider::new(config, public_url, http.clone())?;
        out.insert(name, Arc::new(provider) as Arc<dyn IdentityProvider>);
    }
    Ok(Arc::new(out))
}

impl OidcProvider {
    /// `public_url`: public origin of the auth API; the callback is
    /// `<public_url>/auth/oidc/<name>/callback` (register it at the provider).
    pub fn new(
        config: OidcProviderConfig,
        public_url: &str,
        http: OidcHttp,
    ) -> Result<Self, String> {
        let redirect = format!(
            "{}/auth/oidc/{}/callback",
            public_url.trim_end_matches('/'),
            config.name
        );
        let redirect_uri =
            RedirectUrl::new(redirect).map_err(|e| format!("OIDC redirect URL: {e}"))?;
        IssuerUrl::new(config.issuer.clone()).map_err(|e| format!("OIDC issuer URL: {e}"))?;
        Ok(OidcProvider {
            config,
            redirect_uri,
            http,
            cache: RwLock::new(None),
        })
    }

    async fn metadata(&self, now: i64) -> Result<CoreProviderMetadata, ProviderError> {
        if let Some(c) = self.cache.read().expect("cache lock").as_ref()
            && (c.fetched_at..c.fetched_at + METADATA_TTL_SECS).contains(&now)
        {
            return Ok(c.metadata.clone());
        }
        let issuer = IssuerUrl::new(self.config.issuer.clone())
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
        let metadata = CoreProviderMetadata::discover_async(issuer, &self.http)
            .await
            .map_err(|e| ProviderError::Unavailable(format!("discovery: {e}")))?;
        *self.cache.write().expect("cache lock") = Some(Arc::new(Cached {
            metadata: metadata.clone(),
            fetched_at: now,
        }));
        Ok(metadata)
    }

    fn client(
        &self,
        metadata: CoreProviderMetadata,
    ) -> openidconnect::core::CoreClient<
        openidconnect::EndpointSet,
        openidconnect::EndpointNotSet,
        openidconnect::EndpointNotSet,
        openidconnect::EndpointNotSet,
        openidconnect::EndpointMaybeSet,
        openidconnect::EndpointMaybeSet,
    > {
        CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(self.config.client_id.clone()),
            Some(ClientSecret::new(self.config.client_secret.clone())),
        )
        .set_redirect_uri(self.redirect_uri.clone())
    }
}

fn token_error<RE: std::error::Error + 'static>(
    e: RequestTokenError<RE, StandardErrorResponse<CoreErrorResponseType>>,
) -> ProviderError {
    match e {
        RequestTokenError::ServerResponse(r) => {
            ProviderError::Rejected(format!("token endpoint: {}", r.error()))
        }
        RequestTokenError::Request(e) => ProviderError::Unavailable(format!("token endpoint: {e}")),
        RequestTokenError::Parse(_, _) => {
            ProviderError::Unavailable("token endpoint: unparsable answer".to_owned())
        }
        RequestTokenError::Other(e) => ProviderError::Unavailable(format!("token endpoint: {e}")),
    }
}

#[async_trait]
impl IdentityProvider for OidcProvider {
    async fn authorization_request(&self, now: i64) -> Result<AuthorizationRequest, ProviderError> {
        let client = self.client(self.metadata(now).await?);
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scope(Scope::new("email".to_owned()))
            .add_extra_param("prompt", "select_account")
            .set_pkce_challenge(challenge)
            .url();
        Ok(AuthorizationRequest {
            url: url.to_string(),
            state: state.secret().clone(),
            nonce: nonce.secret().clone(),
            pkce_verifier: verifier.secret().clone(),
        })
    }

    async fn identify(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
        now: i64,
    ) -> Result<ProviderIdentity, ProviderError> {
        let client = self.client(self.metadata(now).await?);
        let token = client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_owned()))
            .request_async(&self.http)
            .await
            .map_err(token_error)?;
        let id_token = token
            .id_token()
            .ok_or_else(|| ProviderError::Rejected("no id_token".to_owned()))?;
        let at = DateTime::<Utc>::from_timestamp(now, 0).unwrap_or_default();
        let verifier = client
            .id_token_verifier()
            .set_time_fn(move || at)
            .set_issue_time_verifier_fn(move |iat| {
                if iat.timestamp() > now + IAT_SKEW_SECS {
                    Err("iat in the future".to_owned())
                } else {
                    Ok(())
                }
            });
        let claims = match id_token.claims(&verifier, &Nonce::new(nonce.to_owned())) {
            Ok(c) => c,
            Err(e) => {
                if matches!(e, ClaimsVerificationError::SignatureVerification(_)) {
                    // Maybe a rotated key: refetch JWKS next time.
                    *self.cache.write().expect("cache lock") = None;
                }
                return Err(ProviderError::Rejected(format!("id_token: {e}")));
            }
        };
        if let Some(expected) = claims.access_token_hash() {
            let alg = id_token
                .signing_alg()
                .map_err(|e| ProviderError::Rejected(e.to_string()))?;
            let key = id_token
                .signing_key(&verifier)
                .map_err(|e| ProviderError::Rejected(e.to_string()))?;
            let actual = AccessTokenHash::from_token(token.access_token(), alg, key)
                .map_err(|e| ProviderError::Rejected(e.to_string()))?;
            if actual != *expected {
                return Err(ProviderError::Rejected("at_hash mismatch".to_owned()));
            }
        }
        Ok(ProviderIdentity {
            subject: claims.subject().to_string(),
            email: claims.email().map(|e| e.to_string()),
            email_verified: claims.email_verified().unwrap_or(false),
        })
    }
}
