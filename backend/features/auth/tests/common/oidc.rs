//! Fake OIDC provider for Seam-1 tests: wiremock serves discovery, JWKS and
//! the token endpoint; ID tokens are signed RS256 with a fake test key
//! (`tests/fixtures/fake_oidc_rsa_key.der`, PKCS#1, test only).

use std::collections::HashMap;

use auth::config::OidcProviderConfig;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use openidconnect::url::Url;
use serde_json::{Value, json};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{Res, T0, TestApp};

pub const CLIENT_ID: &str = "fake-client.apps.example.test";
pub const CLIENT_SECRET: &str = "fake-client-secret";
pub const KID: &str = "fake-oidc-key";
const PRIVATE_KEY: &[u8] = include_bytes!("../fixtures/fake_oidc_rsa_key.der");
const MODULUS: &str = include_str!("../fixtures/fake_oidc_rsa_n.txt");

pub struct FakeOidc {
    pub server: MockServer,
}

impl FakeOidc {
    /// Discovery + JWKS mounted; `expect_discovery` = how many fetches the
    /// test allows (checked when the server drops).
    pub async fn start() -> Self {
        let server = MockServer::start().await;
        let issuer = server.uri();
        Mock::given(method("GET"))
            .and(path("/.well-known/openid-configuration"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{issuer}/authorize"),
                "token_endpoint": format!("{issuer}/token"),
                "jwks_uri": format!("{issuer}/jwks"),
                "response_types_supported": ["code"],
                "subject_types_supported": ["public"],
                "id_token_signing_alg_values_supported": ["RS256"],
                "scopes_supported": ["openid", "email"],
            })))
            .named("discovery")
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/jwks"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "keys": [{
                    "kty": "RSA", "use": "sig", "alg": "RS256", "kid": KID,
                    "n": MODULUS.trim(), "e": "AQAB",
                }]
            })))
            .named("jwks")
            .mount(&server)
            .await;
        FakeOidc { server }
    }

    pub fn issuer(&self) -> String {
        self.server.uri()
    }

    pub fn provider(&self) -> OidcProviderConfig {
        OidcProviderConfig {
            name: "google".to_owned(),
            issuer: self.issuer(),
            client_id: CLIENT_ID.to_owned(),
            client_secret: CLIENT_SECRET.to_owned(),
        }
    }

    /// Valid Google-like claims for `nonce`.
    pub fn claims(&self, nonce: &str, sub: &str, email: &str) -> Value {
        json!({
            "iss": self.issuer(),
            "aud": CLIENT_ID,
            "sub": sub,
            "email": email,
            "email_verified": true,
            "iat": T0,
            "exp": T0 + 3600,
            "nonce": nonce,
        })
    }

    pub fn sign(&self, claims: &Value) -> String {
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(KID.to_owned());
        let key = EncodingKey::from_rsa_der(PRIVATE_KEY);
        jsonwebtoken::encode(&header, claims, &key).unwrap()
    }

    /// The next code exchange (which must carry the PKCE verifier and the
    /// code) answers with an ID token for `claims`.
    pub async fn will_issue(&self, code: &str, claims: &Value) {
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains(format!("code={code}")))
            .and(body_string_contains("code_verifier="))
            .and(body_string_contains("grant_type=authorization_code"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "fake-provider-access-token",
                "token_type": "Bearer",
                "expires_in": 3600,
                "id_token": self.sign(claims),
            })))
            .up_to_n_times(1)
            .mount(&self.server)
            .await;
    }

    /// Requests the fake received at `path`.
    pub async fn hits(&self, p: &str) -> usize {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path() == p)
            .count()
    }
}

/// What `start` gave the browser.
pub struct Started {
    pub res: Res,
    pub params: HashMap<String, String>,
    pub state: String,
    pub nonce: String,
    /// `Cookie` header value the browser sends back (`saas_template_oidc=...`).
    pub cookie: String,
}

pub fn query(url: &str) -> HashMap<String, String> {
    Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

pub fn encode(s: &str) -> String {
    openidconnect::url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

impl TestApp {
    pub async fn google_start(&self, return_to: &str) -> Res {
        self.get(
            &format!("/auth/oidc/google/start?return_to={}", encode(return_to)),
            None,
        )
        .await
    }

    /// Start that must succeed; returns what the browser holds.
    pub async fn google_started(&self, return_to: &str) -> Started {
        let res = self.google_start(return_to).await;
        assert_eq!(res.status, 302, "{:?}", res.body);
        let params = query(res.location.as_deref().unwrap());
        let cookie = format!(
            "saas_template_oidc={}",
            res.cookie("saas_template_oidc").unwrap()
        );
        Started {
            state: params["state"].clone(),
            nonce: params["nonce"].clone(),
            params,
            cookie,
            res,
        }
    }

    pub async fn google_callback(&self, query: &str, cookie: Option<&str>) -> Res {
        self.get(&format!("/auth/oidc/google/callback?{query}"), cookie)
            .await
    }

    /// Full Google sign-in with these claims (nonce filled in); returns the
    /// callback response.
    pub async fn google_sign_in(
        &self,
        fake: &FakeOidc,
        return_to: &str,
        claims: impl FnOnce(&str) -> Value,
    ) -> Res {
        let started = self.google_started(return_to).await;
        fake.will_issue("good-code", &claims(&started.nonce)).await;
        self.google_callback(
            &format!("code=good-code&state={}", encode(&started.state)),
            Some(&started.cookie),
        )
        .await
    }
}
