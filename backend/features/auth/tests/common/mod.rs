//! Seam-1 harness: the `auth` router over an in-memory db, a fake clock and a
//! recording notifier. Codes are read from the sent email, like a user does.
#![allow(dead_code)]

pub mod oidc;
pub mod totp;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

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

/// Fake clock start (the in-memory db judges TTL by the same clock).
pub const T0: i64 = 4_000_000_000;
pub const ORIGIN: &str = "http://localhost:3000";
pub const ISSUER: &str = "https://api.example.test";
pub const AUDIENCE: &str = "saas-template";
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
    /// The user's browser (code-flow cookies), used by `post`, `request_code`, `verify`.
    pub browser: Arc<Browser>,
    router: Router,
}

pub fn app() -> TestApp {
    app_with(vec![])
}

/// The router with these OIDC providers (see `oidc::FakeOidc`).
pub fn app_with(oidc_providers: Vec<OidcProviderConfig>) -> TestApp {
    let clock = FakeClock::at(T0);
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let mail = Arc::new(RecordingNotifier::new());
    let router = auth::app(Infra {
        db: db.clone(),
        clock: Arc::new(clock.clone()),
        notifier: mail.clone(),
        signer: AccessTokenSigner::new(
            SigningKey::parse(SIGNING_KEY).unwrap(),
            ISSUER,
            AUDIENCE,
            900,
        ),
        verifier: Arc::new(jwt_verifier(&clock)),
        cipher: Arc::new(infra_cipher::Keyring::parse(CIPHER_KEYS).unwrap()),
        crypto: Arc::new(auth::data::crypto::RealCrypto::new(CODE_KEY.to_vec()).unwrap()),
        allowed_origins: vec![ORIGIN.to_owned(), "http://localhost:5173".to_owned()],
        cookie_same_site: "Strict".to_owned(),
        oidc_providers: auth::data::oidc::providers(
            oidc_providers,
            PUBLIC_URL,
            infra_http::client(infra_http::DEFAULT_TIMEOUT),
        )
        .unwrap(),
    });
    TestApp {
        db,
        clock,
        mail,
        browser: Arc::default(),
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
    /// `saas_template_refresh` value from `Set-Cookie` (empty when cleared).
    pub fn refresh_cookie(&self) -> Option<String> {
        self.cookie("saas_template_refresh")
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

/// A browser's cookie jar for the email-code cookies (`saas_template_login`,
/// `saas_template_device`): sent like a browser does (by path), replaced or removed
/// (`Max-Age=0`) by `Set-Cookie`. Other cookies are passed by hand in tests.
#[derive(Default)]
pub struct Browser {
    /// name -> (value, path)
    jar: Mutex<BTreeMap<String, (String, String)>>,
}

impl Browser {
    const KEPT: [&str; 2] = ["saas_template_login", "saas_template_device"];

    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// `Cookie` header for a request to `path`, if any cookie applies.
    pub fn cookie_header(&self, path: &str) -> Option<String> {
        let jar = self.jar.lock().unwrap();
        let pairs: Vec<String> = jar
            .iter()
            .filter(|(_, (_, p))| path.starts_with(p.as_str()))
            .map(|(n, (v, _))| format!("{n}={v}"))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }

    /// Value of a kept cookie.
    pub fn get(&self, name: &str) -> Option<String> {
        self.jar.lock().unwrap().get(name).map(|(v, _)| v.clone())
    }

    /// Sets a kept cookie by hand (e.g. a copied or forged value).
    pub fn set(&self, name: &str, value: &str, path: &str) {
        self.jar
            .lock()
            .unwrap()
            .insert(name.to_owned(), (value.to_owned(), path.to_owned()));
    }

    fn keep(&self, res: &Res) {
        let mut jar = self.jar.lock().unwrap();
        for c in &res.set_cookies {
            let mut parts = c.split(';').map(str::trim);
            let Some((name, value)) = parts.next().and_then(|p| p.split_once('=')) else {
                continue;
            };
            if !Self::KEPT.contains(&name) {
                continue;
            }
            let attrs: Vec<&str> = parts.collect();
            let path = attrs
                .iter()
                .find_map(|a| a.strip_prefix("Path="))
                .unwrap_or("/");
            if attrs.contains(&"Max-Age=0") || value.is_empty() {
                jar.remove(name);
            } else {
                jar.insert(name.to_owned(), (value.to_owned(), path.to_owned()));
            }
        }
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
    /// Extra raw `Cookie` pairs (e.g. `saas_template_mfa=...`).
    pub raw_cookie: Option<String>,
    /// Sends this browser's code-flow cookies and keeps the ones set.
    pub browser: Option<Arc<Browser>>,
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
            browser: None,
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
            req = req.header(
                header::COOKIE,
                format!("theme=dark; saas_template_refresh={c}"),
            );
        }
        if let Some(c) = &opts.raw_cookie {
            req = req.header(header::COOKIE, c.as_str());
        }
        if let Some(t) = &opts.bearer {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        if let Some(c) = opts.browser.as_ref().and_then(|b| b.cookie_header(path)) {
            req = req.header(header::COOKIE, c);
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.send(req).await;
        if let Some(b) = &opts.browser {
            b.keep(&res);
        }
        res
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

    /// POST from the user's browser (`self.browser`).
    pub async fn post(&self, path: &str, body: Value) -> Res {
        self.post_in(&self.browser, path, body).await
    }

    /// POST from `browser` (another tab jar, a stranger, ...).
    pub async fn post_in(&self, browser: &Arc<Browser>, path: &str, body: Value) -> Res {
        let opts = Opts {
            browser: Some(browser.clone()),
            ..Opts::default()
        };
        self.post_with(path, Some(body), opts).await
    }

    pub async fn request_code(&self, email: &str) -> Res {
        self.request_code_in(&self.browser, email).await
    }

    pub async fn request_code_in(&self, browser: &Arc<Browser>, email: &str) -> Res {
        let body = json!({"email": email, "locale": "en"});
        self.post_in(browser, "/auth/request-code", body).await
    }

    pub async fn verify(&self, email: &str, code: &str) -> Res {
        self.verify_in(&self.browser, email, code).await
    }

    pub async fn verify_in(&self, browser: &Arc<Browser>, email: &str, code: &str) -> Res {
        let body = json!({"email": email, "code": code});
        self.post_in(browser, "/auth/verify-code", body).await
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

    /// Step 2 of a sign-in with the `saas_template_mfa` cookie value.
    pub async fn mfa_verify(&self, challenge: &str, code: &str) -> Res {
        let opts = Opts {
            raw_cookie: Some(format!("saas_template_mfa={challenge}")),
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
        res.cookie("saas_template_mfa").expect("challenge cookie")
    }
}
