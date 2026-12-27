//! Seam-1 harness: the `auth` router over an in-memory db, a fake clock and a
//! recording notifier. Codes are read from the sent email, like a user does.
#![allow(dead_code)]

pub mod oidc;
pub mod totp;

use std::sync::Arc;

use auth::Infra;
use auth::config::OidcProviderConfig;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use infra_auth::jwt::{AccessTokenSigner, JwtConfig, JwtVerifier, SigningKey, VerificationKeys};
use infra_auth::{TokenVerifier, User};
use infra_clock::{Clock, FakeClock};
use infra_db::Db;
use infra_notifier::{Destination, RecordingNotifier};
use serde_json::{Value, json};
use tower::ServiceExt;

/// Far in the future, so the in-memory db's wall-clock TTL never hides rows.
pub const T0: i64 = 4_000_000_000;
pub const ORIGIN: &str = "http://localhost:3000";
pub const ISSUER: &str = "https://api.example.test";
pub const AUDIENCE: &str = "waba-watchdog";
/// Public origin of the auth API (OIDC redirect URIs).
pub const PUBLIC_URL: &str = "https://api.example.test";
// Fake keys, test only.
const SIGNING_KEY: &str = "t1:MC4CAQAwBQYDK2VwBCIEIAKYrS8PZcUm0+9qTkENj4sjWOGlbN7GpS2QJKVN7K6C";
const VERIFICATION_KEYS: &str = "t1:ThmABKUueHfBfBT5luHMUQ1JdnzI9Qf4DzZtAi8xsg4=";
const CODE_KEY: &[u8] = b"fake-code-key-for-tests-only-32b";
const CIPHER_KEYS: &str = "1:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=";

fn jwt_verifier(clock: &FakeClock) -> JwtVerifier {
    JwtVerifier::new(
        JwtConfig {
            issuer: ISSUER.to_owned(),
            audience: AUDIENCE.to_owned(),
            keys: VerificationKeys::parse(VERIFICATION_KEYS).unwrap(),
        },
        Arc::new(clock.clone()),
    )
}

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    pub mail: Arc<RecordingNotifier>,
    router: Router,
}

pub fn app() -> TestApp {
    app_with(vec![])
}

/// The router with these OIDC providers (see `oidc::FakeOidc`).
pub fn app_with(oidc_providers: Vec<OidcProviderConfig>) -> TestApp {
    let db = Db::memory();
    let clock = FakeClock::at(T0);
    let mail = Arc::new(RecordingNotifier::new());
    let router = auth::app(Infra {
        db: db.clone(),
        clock: Arc::new(clock.clone()),
        http: infra_http::client(infra_http::DEFAULT_TIMEOUT),
        notifier: mail.clone(),
        signer: AccessTokenSigner::new(
            SigningKey::parse(SIGNING_KEY).unwrap(),
            ISSUER,
            AUDIENCE,
            900,
        ),
        verifier: Arc::new(jwt_verifier(&clock)),
        cipher: Arc::new(infra_cipher::Keyring::parse(CIPHER_KEYS).unwrap()),
        code_key: CODE_KEY.to_vec(),
        allowed_origins: vec![ORIGIN.to_owned(), "http://localhost:5173".to_owned()],
        cookie_same_site: "Strict".to_owned(),
        oidc_providers,
        public_url: PUBLIC_URL.to_owned(),
    });
    TestApp {
        db,
        clock,
        mail,
        router,
    }
}

#[derive(Debug)]
pub struct Res {
    pub status: u16,
    pub body: Value,
    /// Raw `Set-Cookie` header, if any.
    pub set_cookie: Option<String>,
    pub retry_after: Option<String>,
    /// Every `Set-Cookie` header.
    pub set_cookies: Vec<String>,
    pub location: Option<String>,
}

impl Res {
    /// `waba_refresh` value from `Set-Cookie` (empty when cleared).
    pub fn refresh_cookie(&self) -> Option<String> {
        self.cookie("waba_refresh")
    }

    /// Value of cookie `name` from the `Set-Cookie` headers.
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.cookie_header(name)?
            .split(';')
            .next()?
            .split_once('=')
            .map(|(_, v)| v.to_owned())
    }

    /// Full `Set-Cookie` header of cookie `name`.
    pub fn cookie_header(&self, name: &str) -> Option<&str> {
        self.set_cookies
            .iter()
            .find(|c| c.split('=').next() == Some(name))
            .map(String::as_str)
    }
}

/// Request options; defaults = what the app sends.
#[derive(Clone)]
pub struct Opts {
    pub origin: Option<&'static str>,
    pub requested_with: bool,
    /// The edge's `X-Edge-Client-Ip` (= `CF-Connecting-IP`).
    pub ip: &'static str,
    /// `X-Forwarded-For` as some front end might set it; never trusted.
    pub forwarded_for: Option<String>,
    pub cookie: Option<String>,
    /// `Authorization: Bearer <token>`.
    pub bearer: Option<String>,
    /// Extra raw `Cookie` pairs (e.g. `waba_mfa=...`).
    pub raw_cookie: Option<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            origin: Some(ORIGIN),
            requested_with: true,
            ip: "203.0.113.7",
            forwarded_for: None,
            cookie: None,
            bearer: None,
            raw_cookie: None,
        }
    }
}

impl TestApp {
    pub async fn post_with(&self, path: &str, body: Option<Value>, opts: Opts) -> Res {
        let mut req = Request::builder()
            .method("POST")
            .uri(path)
            .header("x-edge-client-ip", opts.ip)
            .header(
                "x-forwarded-for",
                opts.forwarded_for
                    .clone()
                    .unwrap_or_else(|| format!("{}, 10.0.0.1", opts.ip)),
            );
        if let Some(o) = opts.origin {
            req = req.header(header::ORIGIN, o);
        }
        if opts.requested_with {
            req = req.header("x-requested-with", "fetch");
        }
        if let Some(c) = &opts.cookie {
            req = req.header(header::COOKIE, format!("theme=dark; waba_refresh={c}"));
        }
        if let Some(c) = &opts.raw_cookie {
            req = req.header(header::COOKIE, c.as_str());
        }
        if let Some(t) = &opts.bearer {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        self.send(req).await
    }

    /// GET (top-level browser navigation: no Origin, no CSRF header).
    pub async fn get(&self, path_and_query: &str, cookie: Option<&str>) -> Res {
        let mut req = Request::builder()
            .method("GET")
            .uri(path_and_query)
            .header("x-edge-client-ip", "203.0.113.7");
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        self.send(req.body(Body::empty()).unwrap()).await
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let h = |name| {
            res.headers()
                .get(name)
                .map(|v: &axum::http::HeaderValue| v.to_str().unwrap().to_owned())
        };
        let set_cookie = h(header::SET_COOKIE);
        let retry_after = h(header::RETRY_AFTER);
        let location = h(header::LOCATION);
        let set_cookies = res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        Res {
            status,
            body: serde_json::from_str(&text).unwrap_or(Value::String(text)),
            set_cookie,
            retry_after,
            set_cookies,
            location,
        }
    }

    pub async fn post(&self, path: &str, body: Value) -> Res {
        self.post_with(path, Some(body), Opts::default()).await
    }

    pub async fn request_code(&self, email: &str) -> Res {
        self.post(
            "/auth/request-code",
            json!({"email": email, "locale": "en"}),
        )
        .await
    }

    pub async fn verify(&self, email: &str, code: &str) -> Res {
        self.post("/auth/verify-code", json!({"email": email, "code": code}))
            .await
    }

    /// Session call with the refresh cookie (refresh, logout, logout-all).
    pub async fn with_cookie(&self, path: &str, cookie: &str) -> Res {
        let opts = Opts {
            cookie: Some(cookie.to_owned()),
            ..Opts::default()
        };
        self.post_with(path, None, opts).await
    }

    /// Emails sent to `to`, oldest first: (subject, body).
    pub fn mails_to(&self, to: &str) -> Vec<(String, String)> {
        self.mail
            .sent()
            .into_iter()
            .filter(|(d, _)| matches!(d, Destination::Email { to: t } if t == to))
            .map(|(_, n)| (n.title, n.body))
            .collect()
    }

    /// The 6-digit code in the last email to `to`.
    pub fn last_code(&self, to: &str) -> String {
        let (_, body) = self.mails_to(to).pop().expect("no email sent");
        body.split(|c: char| !c.is_ascii_digit())
            .find(|w| w.len() == 6)
            .expect("no 6-digit code in the email")
            .to_owned()
    }

    /// Full sign-in; returns (verify response, refresh cookie).
    pub async fn sign_in(&self, email: &str) -> (Res, String) {
        assert_eq!(self.request_code(email).await.status, 202);
        let code = self.last_code(&email.trim().to_lowercase());
        let res = self.verify(email, &code).await;
        assert_eq!(res.status, 200, "{:?}", res.body);
        let cookie = res.refresh_cookie().unwrap();
        (res, cookie)
    }

    /// Verifies an access token the way every other feature does.
    pub async fn verify_access_token(&self, token: &str) -> Result<User, infra_auth::AuthError> {
        jwt_verifier(&self.clock).verify(token).await
    }

    /// Bearer call (two-factor settings routes); `body` None = no body.
    pub async fn bearer(&self, method: &str, path: &str, token: &str, body: Option<Value>) -> Res {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("x-edge-client-ip", "203.0.113.7")
            .header(header::ORIGIN, ORIGIN)
            .header("x-requested-with", "fetch")
            .header(header::AUTHORIZATION, format!("Bearer {token}"));
        let req = match body {
            Some(b) => {
                req = req.header(header::CONTENT_TYPE, "application/json");
                req.body(Body::from(b.to_string()))
            }
            None => req.body(Body::empty()),
        }
        .unwrap();
        self.send(req).await
    }

    /// Step 2 of a sign-in with the `waba_mfa` cookie value.
    pub async fn mfa_verify(&self, challenge: &str, code: &str) -> Res {
        let opts = Opts {
            raw_cookie: Some(format!("waba_mfa={challenge}")),
            ..Opts::default()
        };
        self.post_with("/auth/mfa/verify", Some(json!({ "code": code })), opts)
            .await
    }

    /// Signs in, enrolls TOTP and confirms it. Returns (TOTP secret, recovery
    /// codes, refresh cookie of the now two-factor session).
    pub async fn enroll_totp(&self, email: &str) -> (Vec<u8>, Vec<String>, String) {
        let (res, cookie) = self.sign_in(email).await;
        let token = res.body["access_token"].as_str().unwrap().to_owned();
        let started = self
            .bearer("POST", "/auth/mfa/totp/enroll", &token, None)
            .await;
        assert_eq!(started.status, 200, "{:?}", started.body);
        let secret = totp::secret_of(started.body["manual_key"].as_str().unwrap());
        let code = totp::code(&secret, self.clock.now());
        let confirmed = self
            .bearer(
                "POST",
                "/auth/mfa/totp/confirm",
                &token,
                Some(json!({ "code": code })),
            )
            .await;
        assert_eq!(confirmed.status, 200, "{:?}", confirmed.body);
        let codes = confirmed.body["recovery_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect();
        (secret, codes, cookie)
    }

    /// First factor (email code) for a user with TOTP: the challenge cookie.
    pub async fn first_factor(&self, email: &str) -> String {
        assert_eq!(self.request_code(email).await.status, 202);
        let code = self.last_code(&email.trim().to_lowercase());
        let res = self.verify(email, &code).await;
        assert_eq!(res.status, 200, "{:?}", res.body);
        assert_eq!(res.body["mfa_required"], true, "{:?}", res.body);
        assert!(res.refresh_cookie().is_none(), "no session before step 2");
        res.cookie("waba_mfa").expect("challenge cookie")
    }
}
