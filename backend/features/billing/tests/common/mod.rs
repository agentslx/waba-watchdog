//! Seam-1 harness: the `billing` Lambda over an in-memory db, an in-memory
//! bus, a fake clock, a fake token verifier and a fake `workspace` API
//! (wiremock) that answers `GET /workspace` for the caller, and Paddle with a
//! fake webhook secret against a wiremock Paddle API.
#![allow(dead_code)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use billing::Infra;
use billing::data::checkout_binding::HmacCheckoutBinding;
use billing::domain::repositories::CheckoutBinding;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_clock::{DAY, FakeClock};
use infra_db::Db;
use infra_event_bus::{Envelope, MemoryBus};
use infra_payments::paddle::{Paddle, PaddleConfig, PriceBook, signature_header};
use infra_payments::{MemoryPayments, PaymentProvider};
use infra_runtime::testing::{invoke_lambda, schedule_event, send, sns_event};
use serde_json::{Value, json};
use shared_entities::workspace::{VERSION, WorkspaceCreated, event_types};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const ANN: &str = "token-ann";
pub const BEN: &str = "token-ben";
pub const CAROL: &str = "token-carol";
/// Platform admin (role `admin`).
pub const OP: &str = "token-op";
/// Fake Paddle values (fixtures use these price ids).
pub const PADDLE_SECRET: &str = "pdl_ntfset_fake_secret";
pub const PADDLE_KEY: &str = "pdl_sdbx_apikey_fake";
pub const PADDLE_PRICES: &str = "starter_monthly=pri_starter_m,starter_annual=pri_starter_y,\
pro_monthly=pri_pro_m,pro_annual=pri_pro_y,agency_monthly=pri_agency_m,agency_annual=pri_agency_y,\
agency_extra_waba_monthly=pri_extra_m,agency_extra_waba_annual=pri_extra_y,\
agency_bulk_waba_monthly=pri_bulk_m,agency_bulk_waba_annual=pri_bulk_y,\
starter_annual_b=pri_starter_y_b,pro_monthly_b=pri_pro_m_b,pro_annual_b=pri_pro_y_b,\
agency_monthly_b=pri_agency_m_b,agency_annual_b=pri_agency_y_b,\
agency_extra_waba_monthly_b=pri_extra_m_b,agency_extra_waba_annual_b=pri_extra_y_b,\
agency_bulk_waba_monthly_b=pri_bulk_m_b,agency_bulk_waba_annual_b=pri_bulk_y_b,\
starter_annual_c=pri_starter_y_c,pro_monthly_c=pri_pro_m_c,pro_annual_c=pri_pro_y_c,\
agency_monthly_c=pri_agency_m_c,agency_annual_c=pri_agency_y_c,\
agency_extra_waba_monthly_c=pri_extra_m_c,agency_extra_waba_annual_c=pri_extra_y_c,\
agency_bulk_waba_monthly_c=pri_bulk_m_c,agency_bulk_waba_annual_c=pri_bulk_y_c";
pub const APP_URL: &str = "https://app.example";
/// Fake `checkout_binding_key`.
pub const BINDING_KEY: &str = "fake-checkout-binding-key-for-tests-only";

pub fn binding() -> HmacCheckoutBinding {
    HmacCheckoutBinding::parse(BINDING_KEY).unwrap()
}

/// The `workspace_token` billing puts into a checkout for `workspace_id`.
pub fn workspace_token(workspace_id: &str) -> String {
    binding().token(workspace_id)
}

/// 2027-01-01T00:00:00Z
pub const T0: i64 = 1_798_761_600;

pub struct TestApp {
    pub db: Db,
    pub bus: MemoryBus,
    pub clock: FakeClock,
    pub workspace_api: MockServer,
    pub paddle_api: MockServer,
    billing: billing::Billing,
}

/// The Lambda with Paddle (wiremock API).
pub async fn app() -> TestApp {
    let clock = FakeClock::at(T0);
    let paddle_api = MockServer::start().await;
    let paddle = Paddle::new(
        PaddleConfig {
            api_base: paddle_api.uri(),
            api_key: PADDLE_KEY.to_owned(),
            webhook_secret: PADDLE_SECRET.to_owned(),
            prices: PriceBook::parse(PADDLE_PRICES).unwrap(),
            agency: billing::config::agency_tiers(),
            tolerance_secs: 300,
            clock: Arc::new(clock.clone()),
        },
        infra_http::client(infra_http::DEFAULT_TIMEOUT),
    );
    build(Arc::new(paddle), paddle_api, clock).await
}

/// The Lambda with the in-memory payments fake (discounts, webhooks signed
/// by the fake); returns the fake for setup and assertions.
pub async fn app_with_fake_payments() -> (TestApp, MemoryPayments) {
    let clock = FakeClock::at(T0);
    let fake = MemoryPayments::with_clock(Arc::new(clock.clone()));
    let unused = MockServer::start().await;
    (build(Arc::new(fake.clone()), unused, clock).await, fake)
}

/// Like [`app_with_fake_payments`], but the fake holds prices only for
/// these provider price bands (`"b"`, `"c"`) besides the list prices.
pub async fn app_with_price_bands(bands: &[&str]) -> (TestApp, MemoryPayments) {
    let clock = FakeClock::at(T0);
    let fake = MemoryPayments::with_clock(Arc::new(clock.clone()));
    fake.set_price_bands(bands);
    let unused = MockServer::start().await;
    (build(Arc::new(fake.clone()), unused, clock).await, fake)
}

async fn build(
    payments: Arc<dyn PaymentProvider>,
    paddle_api: MockServer,
    clock: FakeClock,
) -> TestApp {
    let user = |id: &str, email: &str| User::new(UserId::new(id), email, true, vec![]);
    let verifier = FakeTokenVerifier::new()
        .with(
            ANN,
            user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example"),
        )
        .with(
            BEN,
            user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02", "ben@agency.example"),
        )
        .with(
            CAROL,
            user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03", "carol@shop.example"),
        )
        .with(
            OP,
            User::new(
                UserId::new("user_op"),
                "op@watchdog.example",
                true,
                vec!["admin".to_owned()],
            )
            // Admin routes need a two-step verified session.
            .with_amr(&["email", "otp"])
            .with_mfa_enrolled(true),
        );
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let bus = MemoryBus::new();
    let workspace_api = MockServer::start().await;
    let billing = billing::app(Infra {
        db: db.clone(),
        verifier: Arc::new(verifier),
        bus: Arc::new(bus.clone()),
        clock: Arc::new(clock.clone()),
        workspace_api_url: workspace_api.uri(),
        checkout_binding: Arc::new(binding()),
        http: infra_http::client(infra_http::DEFAULT_TIMEOUT),
        payments,
        app_url: APP_URL.to_owned(),
    });
    TestApp {
        db,
        bus,
        clock,
        workspace_api,
        paddle_api,
        billing,
    }
}

pub struct Res {
    pub status: u16,
    pub body: Value,
}

impl TestApp {
    /// The fake `workspace` API knows `token`'s Workspace.
    pub async fn workspace_of(&self, token: &str, workspace_id: &str, created_at: i64) {
        Mock::given(method("GET"))
            .and(path("/workspace"))
            .and(header("authorization", format!("Bearer {token}").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "user": {"id": "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0e99", "email": "x@acme.example", "language": null, "is_admin": false},
                "member": {"role": "owner"},
                "workspace": {
                    "id": workspace_id, "timezone": "UTC", "currency": "USD",
                    "onboarding_completed": true, "created_at": created_at
                }
            })))
            .mount(&self.workspace_api)
            .await;
    }

    /// The fake `workspace` API answers `token` with an error.
    pub async fn workspace_refuses(&self, token: &str, status: u16, code: &str) {
        Mock::given(method("GET"))
            .and(path("/workspace"))
            .and(header("authorization", format!("Bearer {token}").as_str()))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({ "code": code })))
            .mount(&self.workspace_api)
            .await;
    }

    pub async fn get(&self, uri: &str, headers: &[(&str, &str)]) -> Res {
        self.request("GET", uri, headers, String::new()).await
    }

    pub async fn request(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: String,
    ) -> Res {
        let mut req = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let res = send(self.billing.router(), req.body(Body::from(body)).unwrap()).await;
        Res {
            status: res.status.as_u16(),
            body: serde_json::from_str(&res.body).unwrap_or(Value::String(res.body)),
        }
    }

    pub async fn send_json(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Value,
    ) -> Res {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = send(
            self.billing.router(),
            req.body(Body::from(body.to_string())).unwrap(),
        )
        .await;
        Res {
            status: res.status.as_u16(),
            body: serde_json::from_str(&res.body).unwrap_or(Value::String(res.body)),
        }
    }

    /// Admin view of a Workspace's Plan and overrides.
    pub async fn admin_view(&self, workspace_id: &str, token: &str) -> Res {
        let uri = format!("/billing/admin/workspaces/{workspace_id}");
        self.get(&uri, &[("authorization", &format!("Bearer {token}"))])
            .await
    }

    /// Sets (or with `"value": null` clears) an override as `token`.
    pub async fn set_override(&self, workspace_id: &str, token: &str, body: Value) -> Res {
        let uri = format!("/billing/admin/workspaces/{workspace_id}/overrides");
        self.send_json("POST", &uri, Some(token), body).await
    }

    /// Fires the override expiry schedule.
    pub async fn run_override_expiry(&self) {
        self.lambda(schedule_event(billing::END_EXPIRED_OVERRIDES_JOB))
            .await
            .unwrap();
    }

    /// Audit entries of a Workspace, newest first (read through the module).
    pub async fn audit(&self, workspace_id: &str) -> Vec<infra_audit::AuditEntry> {
        infra_audit::AuditLog::new(self.db.clone())
            .list(&infra_audit::AuditQuery::workspace(workspace_id, 100))
            .await
            .unwrap()
            .items
    }

    /// `GET /billing` as the user with `token`.
    pub async fn billing(&self, token: &str) -> Res {
        self.get("/billing", &[("authorization", &format!("Bearer {token}"))])
            .await
    }

    /// `POST <uri>` with a JSON body as the user with `token`.
    pub async fn post(&self, uri: &str, token: &str, body: Value) -> Res {
        let auth = format!("Bearer {token}");
        self.request(
            "POST",
            uri,
            &[
                ("authorization", &auth),
                ("content-type", "application/json"),
            ],
            body.to_string(),
        )
        .await
    }

    /// A recorded-shape Paddle webhook body from `tests/fixtures/paddle_webhooks`,
    /// as our checkout makes it: `custom_data.workspace_token` is filled in
    /// for the fixture's `workspace_id` (fixtures keep the placeholder
    /// `"workspace_token": "<signed>"`).
    pub fn fixture(name: &str) -> String {
        let raw = Self::raw_fixture(name);
        let ws =
            serde_json::from_str::<Value>(&raw).unwrap()["data"]["custom_data"]["workspace_id"]
                .as_str()
                .map(workspace_token);
        match ws {
            Some(token) => raw.replace("<signed>", &token),
            None => raw,
        }
    }

    /// The fixture exactly as stored (placeholder token: not valid).
    pub fn raw_fixture(name: &str) -> String {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/paddle_webhooks")
            .join(format!("{name}.json"));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    /// Delivers `body` as Paddle does, signed now with the fake secret.
    pub async fn paddle_body(&self, body: String) -> Res {
        use infra_clock::Clock;
        let sig = signature_header(PADDLE_SECRET, self.clock.now(), &body);
        self.paddle_signed(body, Some(&sig)).await
    }

    /// Delivers the fixture `name`, signed now.
    pub async fn paddle(&self, name: &str) -> Res {
        self.paddle_body(Self::fixture(name)).await
    }

    pub async fn paddle_signed(&self, body: String, signature: Option<&str>) -> Res {
        let mut headers = vec![("content-type", "application/json")];
        if let Some(s) = signature {
            headers.push(("paddle-signature", s));
        }
        self.request("POST", "/billing/webhooks/paddle", &headers, body)
            .await
    }

    /// Delivers `workspace.created` as SNS does (Lambda event).
    pub async fn deliver_workspace_created(&self, workspace_id: &str, created_at: i64) {
        let payload = WorkspaceCreated {
            workspace_id: workspace_id.to_owned(),
            owner_user_id: "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01".to_owned(),
            created_at,
        };
        let envelope = Envelope::new(
            event_types::WORKSPACE_CREATED,
            VERSION,
            created_at,
            &payload,
        )
        .unwrap()
        .with_id(format!("workspace.created:{workspace_id}"))
        .workspace(workspace_id);
        self.lambda(sns_event(&[envelope])).await.unwrap();
    }

    /// Delivers `regional_band.countries` (from `ingest`) as SNS does.
    pub async fn deliver_band_countries(
        &self,
        workspace_id: &str,
        countries: &[Option<&str>],
        as_of: i64,
    ) {
        use shared_entities::regional_band::{self, BandCountries};
        let payload = BandCountries::of_numbers(
            workspace_id,
            countries.iter().map(|c| c.map(str::to_owned)),
            as_of,
        );
        let envelope = Envelope::new(
            regional_band::event_types::BAND_COUNTRIES,
            regional_band::VERSION,
            as_of,
            &payload,
        )
        .unwrap()
        .with_id(format!("regional_band.countries:{workspace_id}:{as_of}"))
        .workspace(workspace_id);
        self.lambda(sns_event(&[envelope])).await.unwrap();
    }

    /// Fires the trial-expiry schedule.
    pub async fn run_trial_expiry(&self) {
        self.lambda(schedule_event(billing::END_EXPIRED_TRIALS_JOB))
            .await
            .unwrap();
    }

    pub async fn lambda(&self, payload: Value) -> Result<Value, infra_runtime::Error> {
        invoke_lambda(&self.billing.lambda(), payload).await
    }

    pub fn days(&self, n: i64) {
        self.clock.advance(n * DAY);
    }
}
