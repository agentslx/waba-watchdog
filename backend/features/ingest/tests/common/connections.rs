//! Seam-1 harness for Meta App Connection management: the `ingest` router
//! with a fake token verifier and the fake Meta Graph server; Workspaces are
//! provisioned through the real `workspace` router on the same db.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_cipher::Keyring;
use infra_db::Db;
use infra_event_bus::MemoryBus;
use infra_meta_graph::fake::{DEFAULT_APP_ID, FakeMeta, FakeToken, FakeWaba};
use infra_meta_graph::{GraphClient, RetryPolicy};
use infra_runtime::testing::send;
use ingest::Infra;
use ingest::domain::entities::tech_provider::ProductApp;
use serde_json::{Value, json};
use shared_entities::flag_catalog::CATALOG;

use super::{TEST_KEYRING, phone_hash_key};

/// 2027-01-01T10:00:00Z.
pub const T0: i64 = 1_798_797_600;

/// App users (our access tokens), each owner of a Workspace once provisioned.
pub const ANN: &str = "token-ann";
pub const BEN: &str = "token-ben";
/// A signed-in user whose Profile was never provisioned.
pub const NEWBIE: &str = "token-newbie";

/// Fake Meta system user tokens (test only).
pub const META_TOKEN: &str = "EAAFakeSystemUserTokenAnn0001abcd";
pub const META_TOKEN_2: &str = "EAAFakeSystemUserTokenAnn0002wxyz";
pub const BEN_META_TOKEN: &str = "EAAFakeSystemUserTokenBen0001qrst";

/// Ann's Meta app (her tokens are created in it) and its fake App Secret.
pub const META_APP_ID: &str = DEFAULT_APP_ID;
pub const META_APP_SECRET: &str = "fake-meta-app-secret-0001";

/// The product's own Meta app (Tech Provider): App ID, fake App Secret and
/// webhook verify token (test only).
pub const PRODUCT_APP_ID: &str = "5001";
pub const PRODUCT_APP_SECRET: &str = "fake-product-app-secret-0001";
pub const PRODUCT_VERIFY_TOKEN: &str = "fake-product-verify-token-0001";

/// WABA 1001 (EUR): 2 Phone Numbers, 3 Templates. WABA 1002 (BRL): 1 Phone Number.
pub const WABA: &str = "1001";
pub const WABA_2: &str = "1002";

pub struct ConnectionsApp {
    pub db: Db,
    pub bus: MemoryBus,
    pub meta: FakeMeta,
    pub infra: Infra,
    /// The clock of `infra` and the db (move time in tests).
    pub clock: Arc<infra_clock::FakeClock>,
    workspace: Router,
}

pub struct Res {
    pub status: u16,
    pub body: Value,
    pub raw: String,
    pub retry_after: Option<String>,
}

fn user(id: &str, email: &str) -> User {
    User::new(UserId::new(id), email, true, vec![])
}

impl ConnectionsApp {
    pub async fn new() -> Self {
        let meta = FakeMeta::start().await;
        meta.add_waba(
            FakeWaba::new(WABA, "Acme Support", "EUR")
                .phone("2001", "+1 555-0100", "Acme", "GREEN")
                .phone("2002", "+1 555-0101", "Acme Sales", "YELLOW")
                .template("3001", "order_update", "en_US", "APPROVED", "UTILITY")
                .template("3002", "spring_sale", "en_US", "APPROVED", "MARKETING")
                .template("3003", "login_code", "en_US", "APPROVED", "AUTHENTICATION"),
        );
        meta.add_waba(FakeWaba::new(WABA_2, "Acme Brasil", "BRL").phone(
            "2003",
            "+55 11 5555-0100",
            "Acme BR",
            "GREEN",
        ));
        meta.add_app(META_APP_ID, META_APP_SECRET);
        meta.add_app(PRODUCT_APP_ID, PRODUCT_APP_SECRET);
        meta.add_token(META_TOKEN, FakeToken::read_only(&[WABA]));
        meta.add_token(META_TOKEN_2, FakeToken::read_only(&[WABA]));
        meta.add_token(BEN_META_TOKEN, FakeToken::read_only(&[WABA, WABA_2]));

        let verifier = Arc::new(
            FakeTokenVerifier::new()
                .with(
                    ANN,
                    user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example"),
                )
                .with(
                    BEN,
                    user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02", "ben@agency.example"),
                )
                .with(
                    NEWBIE,
                    user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03", "new@acme.example"),
                ),
        );
        let fake_clock = Arc::new(infra_clock::FakeClock::at(T0));
        let clock: infra_clock::SharedClock = fake_clock.clone();
        let db = Db::memory().with_clock(clock.clone());
        let bus = MemoryBus::new();
        let http = infra_http::client(infra_http::DEFAULT_TIMEOUT);
        let infra = Infra {
            db: db.clone(),
            cipher: Arc::new(Keyring::parse(TEST_KEYRING).unwrap()),
            bus: Arc::new(bus.clone()),
            phone_hash_key: Arc::new(phone_hash_key()),
            clock: clock.clone(),
            verifier: verifier.clone(),
            graph: GraphClient::new(http, meta.base_url()).with_retry(RetryPolicy::fast()),
            // The product catalog (`waba_connections` on), uncached.
            flags: Arc::new(infra_flags::Flags::new(db.clone(), CATALOG).with_ttl(Duration::ZERO)),
            // The product's own Meta app (Tech Provider, Embedded Signup).
            tech_provider: Some(Arc::new(ProductApp::new(
                PRODUCT_APP_ID,
                PRODUCT_APP_SECRET,
                PRODUCT_VERIFY_TOKEN,
            ))),
        };
        let workspace = workspace::app(workspace::Infra {
            db: db.clone(),
            verifier,
            bus: Arc::new(MemoryBus::new()),
            clock,
            flags: Arc::new(infra_flags::Flags::new(db.clone(), &[])),
        });
        ConnectionsApp {
            db,
            bus,
            meta,
            infra,
            clock: fake_clock,
            workspace,
        }
    }

    pub fn app(&self) -> Router {
        ingest::app(self.infra.clone())
    }

    /// Provisions the user's Workspace (`GET /workspace`), returns its id.
    pub async fn workspace_of(&self, token: &str) -> String {
        let req = Request::get("/workspace")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let res = send(self.workspace.clone(), req).await;
        let body: Value = serde_json::from_str(&res.body).unwrap();
        body["workspace"]["id"].as_str().unwrap().to_owned()
    }

    pub async fn call(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Res {
        let mut req = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let response = tower::ServiceExt::oneshot(self.app(), req).await.unwrap();
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .map(|v| v.to_str().unwrap().to_owned());
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        let raw = String::from_utf8(bytes.to_vec()).unwrap();
        Res {
            status,
            body: serde_json::from_str(&raw).unwrap_or(Value::Null),
            raw,
            retry_after,
        }
    }

    pub async fn connect(&self, user: &str, meta_token: &str) -> Res {
        self.call(
            "POST",
            "/connections",
            Some(user),
            Some(json!({ "system_user_token": meta_token })),
        )
        .await
    }

    /// Sets (`Some`) or clears a feature flag value, as the admin portal does.
    pub async fn set_flag(&self, name: &str, workspace_id: Option<&str>, enabled: Option<bool>) {
        let scope = match workspace_id {
            Some(ws) => infra_flags::Scope::Workspace(ws.to_owned()),
            None => infra_flags::Scope::Global,
        };
        infra_flags::FlagStore::new(self.db.clone())
            .set(name, &scope, enabled, T0, "op")
            .await
            .unwrap();
    }

    /// POSTs a webhook body signed with `app_secret` (Meta's
    /// `X-Hub-Signature-256`).
    pub async fn post_webhook(&self, connection_id: &str, body: &str, app_secret: &str) -> u16 {
        self.post_signed(&format!("/webhooks/meta/{connection_id}"), body, app_secret)
            .await
    }

    /// POSTs a webhook of the product's own Meta app (Tech Provider).
    pub async fn post_app_webhook(&self, body: &str, app_secret: &str) -> u16 {
        self.post_signed("/webhooks/meta/tech-provider", body, app_secret)
            .await
    }

    async fn post_signed(&self, path: &str, body: &str, app_secret: &str) -> u16 {
        use hmac::{Hmac, Mac};
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(app_secret.as_bytes()).unwrap();
        mac.update(body.as_bytes());
        let signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
        let req = Request::post(path)
            .header("x-hub-signature-256", signature)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        tower::ServiceExt::oneshot(self.app(), req)
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    pub async fn list(&self, user: &str) -> Res {
        self.call("GET", "/connections", Some(user), None).await
    }
}
