//! Fake Meta Graph server for tests (feature `fake`): a wiremock server that
//! answers like Graph API for the calls [`crate::GraphClient`] makes, from
//! in-memory tokens and WABAs. Fake values only.
//!
//! ```ignore
//! let meta = FakeMeta::start().await;
//! meta.add_waba(FakeWaba::new("1001", "Acme", "EUR").phone("2001", "+1 555 0100", "Acme", "GREEN"));
//! meta.add_token("fake-token", FakeToken::read_only(&["1001"]));
//! meta.add_app("4001", "fake-app-secret");              // App ID + App Secret (webhook mode)
//! meta.add_signup_code("code-1", "4001", "fake-token");   // Embedded Signup code -> token (single use)
//! meta.throttle_next(1, 80008, Some(1));                  // next answer: throttled
//! let graph = GraphClient::new(http, meta.base_url()).with_retry(RetryPolicy::fast());
//! ```

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::{GRAPH_API_VERSION, SCOPE_MANAGEMENT, SCOPE_MESSAGING};

/// A system user token known to the fake.
#[derive(Debug, Clone)]
pub struct FakeToken {
    pub valid: bool,
    pub scopes: Vec<String>,
    /// WABA ids listed in `granular_scopes`; `None` = not listed (token reaches
    /// every WABA of the fake).
    pub waba_ids: Option<Vec<String>>,
    /// The Meta app the token was created in (`debug_token` `app_id`).
    pub app_id: String,
    /// May call `POST /{waba}/subscribed_apps` (else a permission error).
    pub can_subscribe: bool,
}

/// App id of tokens unless [`FakeToken::for_app`] says otherwise.
pub const DEFAULT_APP_ID: &str = "4000";

impl FakeToken {
    /// Only `whatsapp_business_management`, on these WABAs.
    pub fn read_only(waba_ids: &[&str]) -> Self {
        FakeToken {
            valid: true,
            scopes: vec![SCOPE_MANAGEMENT.to_owned()],
            waba_ids: Some(waba_ids.iter().map(|s| (*s).to_owned()).collect()),
            app_id: DEFAULT_APP_ID.to_owned(),
            can_subscribe: true,
        }
    }

    /// Management + messaging (can send messages: not read-only).
    pub fn with_messaging(mut self) -> Self {
        self.scopes.push(SCOPE_MESSAGING.to_owned());
        self
    }

    /// Meta lists no target ids for the scope.
    pub fn without_targets(mut self) -> Self {
        self.waba_ids = None;
        self
    }

    /// Created in another Meta app.
    pub fn for_app(mut self, app_id: &str) -> Self {
        self.app_id = app_id.to_owned();
        self
    }

    /// Meta refuses `subscribed_apps` for this token (permission error).
    pub fn cannot_subscribe(mut self) -> Self {
        self.can_subscribe = false;
        self
    }

    /// Valid token without any WhatsApp scope.
    pub fn no_whatsapp_scope() -> Self {
        FakeToken {
            valid: true,
            scopes: vec!["business_management".to_owned()],
            waba_ids: Some(vec![]),
            app_id: DEFAULT_APP_ID.to_owned(),
            can_subscribe: true,
        }
    }

    /// Expired or revoked.
    pub fn expired() -> Self {
        FakeToken {
            valid: false,
            scopes: vec![],
            waba_ids: Some(vec![]),
            app_id: DEFAULT_APP_ID.to_owned(),
            can_subscribe: true,
        }
    }

    fn reaches(&self, waba_id: &str) -> bool {
        self.valid
            && self.scopes.iter().any(|s| s == SCOPE_MANAGEMENT)
            && self
                .waba_ids
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| id == waba_id))
    }
}

/// A WABA with its Phone Numbers and Templates.
#[derive(Debug, Clone)]
pub struct FakeWaba {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub timezone_id: String,
    pub phone_numbers: Vec<Value>,
    pub templates: Vec<Value>,
    /// `pricing_analytics` data points returned for this WABA.
    pub pricing_points: Vec<Value>,
    /// `template_analytics` data points (flat Meta shape: `template_id`,
    /// `start`, `sent`, `delivered`).
    pub template_analytics_points: Vec<Value>,
    /// Whether `is_enabled_for_insights` was enabled.
    pub insights_enabled: bool,
}

impl FakeWaba {
    pub fn new(id: &str, name: &str, currency: &str) -> Self {
        FakeWaba {
            id: id.to_owned(),
            name: name.to_owned(),
            currency: currency.to_owned(),
            timezone_id: "1".to_owned(),
            phone_numbers: vec![],
            templates: vec![],
            pricing_points: vec![],
            template_analytics_points: vec![],
            insights_enabled: false,
        }
    }

    /// `pricing_analytics` data points (Meta's JSON shape: `start`, `country`,
    /// `pricing_type`, `pricing_category`, `volume`, optional `cost`).
    pub fn pricing_points(mut self, points: Vec<Value>) -> Self {
        self.pricing_points = points;
        self
    }

    /// `template_analytics` data points (flat shape: `template_id`, `start`,
    /// `sent`, `delivered`; `end` is optional).
    pub fn template_analytics_points(mut self, points: Vec<Value>) -> Self {
        self.template_analytics_points = points;
        self
    }

    /// Marks the WABA as already opted in (for tests).
    pub fn insights_enabled(mut self, enabled: bool) -> Self {
        self.insights_enabled = enabled;
        self
    }

    pub fn phone(mut self, id: &str, display: &str, verified_name: &str, quality: &str) -> Self {
        self.phone_numbers.push(json!({
            "id": id,
            "display_phone_number": display,
            "verified_name": verified_name,
            "quality_rating": quality,
        }));
        self
    }

    pub fn template(
        mut self,
        id: &str,
        name: &str,
        language: &str,
        status: &str,
        category: &str,
    ) -> Self {
        self.templates.push(json!({
            "id": id,
            "name": name,
            "language": language,
            "status": status,
            "category": category,
        }));
        self
    }

    /// A Template given as Meta's JSON (any fields: `correct_category`,
    /// `previous_category`, `components`, ...). Needs `id` and `name`.
    pub fn template_json(mut self, template: Value) -> Self {
        self.templates.push(template);
        self
    }

    /// `n` approved Utility Templates with generated ids (paging tests).
    pub fn many_templates(mut self, n: usize) -> Self {
        for i in 0..n {
            let id = format!("{}{:04}", self.id, i);
            self = self.template(
                &id,
                &format!("template_{i}"),
                "en_US",
                "APPROVED",
                "UTILITY",
            );
        }
        self
    }
}

/// One `pricing_analytics` call the fake answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricingCall {
    pub waba_id: String,
    pub start: i64,
    pub end: i64,
    pub granularity: String,
}

/// One `template_analytics` call the fake answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateAnalyticsCall {
    pub waba_id: String,
    pub template_ids: Vec<String>,
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone)]
enum Fault {
    Throttle {
        code: i64,
        regain_minutes: Option<u64>,
        retry_after_secs: Option<u64>,
    },
    Status(u16),
}

#[derive(Default)]
struct State {
    tokens: HashMap<String, FakeToken>,
    wabas: HashMap<String, FakeWaba>,
    /// App id -> App Secret.
    apps: HashMap<String, String>,
    /// Embedded Signup code -> (app id it was issued to, token it gives).
    signup_codes: HashMap<String, (String, String)>,
    /// WABA id -> app ids subscribed to its webhooks.
    subscriptions: HashMap<String, Vec<String>>,
    faults: VecDeque<Fault>,
    page_size: Option<usize>,
    /// Paths (without version and query) of every request, in order.
    requests: Vec<String>,
    /// `pricing_analytics` calls, in order.
    pricing_calls: Vec<PricingCall>,
    /// `template_analytics` calls, in order.
    template_analytics_calls: Vec<TemplateAnalyticsCall>,
}

/// The fake server. Keep it alive for the whole test.
pub struct FakeMeta {
    server: MockServer,
    state: Arc<Mutex<State>>,
}

impl FakeMeta {
    pub async fn start() -> Self {
        let server = MockServer::start().await;
        let state = Arc::new(Mutex::new(State::default()));
        Mock::given(any())
            .respond_with(Responder {
                state: state.clone(),
            })
            .mount(&server)
            .await;
        FakeMeta { server, state }
    }

    /// Base URL for `GraphClient::new` (version included).
    pub fn base_url(&self) -> String {
        format!("{}/{GRAPH_API_VERSION}", self.server.uri())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("fake meta state")
    }

    pub fn add_token(&self, token: &str, info: FakeToken) {
        self.state().tokens.insert(token.to_owned(), info);
    }

    /// Meta revokes the token (it answers code 190 from now on).
    pub fn revoke_token(&self, token: &str) {
        if let Some(t) = self.state().tokens.get_mut(token) {
            t.valid = false;
        }
    }

    pub fn add_waba(&self, waba: FakeWaba) {
        self.state().wabas.insert(waba.id.clone(), waba);
    }

    /// Changes a Template of a WABA in place (merges the JSON fields), e.g.
    /// Meta reclassifies it between two polls.
    pub fn update_template(&self, waba_id: &str, template_id: &str, fields: Value) {
        let mut state = self.state();
        let Some(waba) = state.wabas.get_mut(waba_id) else {
            return;
        };
        for t in &mut waba.templates {
            if t["id"] == template_id
                && let (Some(target), Some(patch)) = (t.as_object_mut(), fields.as_object())
            {
                for (k, v) in patch {
                    target.insert(k.clone(), v.clone());
                }
            }
        }
    }

    /// Changes a Phone Number of a WABA in place (merges the JSON fields),
    /// e.g. Meta lowers its `quality_rating` between two polls.
    pub fn update_phone(&self, waba_id: &str, phone_id: &str, fields: Value) {
        let mut state = self.state();
        let Some(waba) = state.wabas.get_mut(waba_id) else {
            return;
        };
        for p in &mut waba.phone_numbers {
            if p["id"] == phone_id
                && let (Some(target), Some(patch)) = (p.as_object_mut(), fields.as_object())
            {
                for (k, v) in patch {
                    target.insert(k.clone(), v.clone());
                }
            }
        }
    }

    /// A Meta app: `app_id|app_secret` is accepted as its app access token.
    pub fn add_app(&self, app_id: &str, app_secret: &str) {
        self.state()
            .apps
            .insert(app_id.to_owned(), app_secret.to_owned());
    }

    /// An Embedded Signup authorization code issued to `app_id`: `GET
    /// /oauth/access_token` with that app's id + secret exchanges it once
    /// for `token` (add the token with [`FakeMeta::add_token`]).
    pub fn add_signup_code(&self, code: &str, app_id: &str, token: &str) {
        self.state()
            .signup_codes
            .insert(code.to_owned(), (app_id.to_owned(), token.to_owned()));
    }

    /// App ids subscribed to the WABA's webhooks (`subscribed_apps`).
    pub fn subscribed_apps(&self, waba_id: &str) -> Vec<String> {
        self.state()
            .subscriptions
            .get(waba_id)
            .cloned()
            .unwrap_or_default()
    }

    /// The next `n` answers are throttled with Graph error `code` (e.g.
    /// 80008), with `X-Business-Use-Case-Usage` regain minutes when given.
    pub fn throttle_next(&self, n: usize, code: i64, regain_minutes: Option<u64>) {
        let mut state = self.state();
        for _ in 0..n {
            state.faults.push_back(Fault::Throttle {
                code,
                regain_minutes,
                retry_after_secs: None,
            });
        }
    }

    /// The next `n` answers are HTTP 429 with `Retry-After: secs`.
    pub fn too_many_requests_next(&self, n: usize, retry_after_secs: u64) {
        let mut state = self.state();
        for _ in 0..n {
            state.faults.push_back(Fault::Throttle {
                code: 4,
                regain_minutes: None,
                retry_after_secs: Some(retry_after_secs),
            });
        }
    }

    /// The next `n` answers are plain HTTP `status` (e.g. 500).
    pub fn fail_next(&self, n: usize, status: u16) {
        let mut state = self.state();
        for _ in 0..n {
            state.faults.push_back(Fault::Status(status));
        }
    }

    /// Page size for list calls (default: the request's `limit`).
    pub fn page_size(&self, n: usize) {
        self.state().page_size = Some(n);
    }

    /// Paths requested so far (`debug_token`, `1001`, `1001/phone_numbers`,
    /// `POST 1001/subscribed_apps`, ...). Non-GET calls carry their method.
    pub fn requests(&self) -> Vec<String> {
        self.state().requests.clone()
    }

    /// `pricing_analytics` calls answered, in order.
    pub fn pricing_calls(&self) -> Vec<PricingCall> {
        self.state().pricing_calls.clone()
    }

    /// `template_analytics` calls answered, in order.
    pub fn template_analytics_calls(&self) -> Vec<TemplateAnalyticsCall> {
        self.state().template_analytics_calls.clone()
    }

    /// Whether `is_enabled_for_insights` was enabled for the WABA.
    pub fn insights_enabled(&self, waba_id: &str) -> bool {
        self.state()
            .wabas
            .get(waba_id)
            .is_some_and(|w| w.insights_enabled)
    }
}

struct Responder {
    state: Arc<Mutex<State>>,
}

fn graph_error(status: u16, code: i64, subcode: Option<i64>, message: &str) -> ResponseTemplate {
    let mut error = json!({
        "message": message,
        "type": "OAuthException",
        "code": code,
        "fbtrace_id": "FakeTrace",
    });
    if let Some(sub) = subcode {
        error["error_subcode"] = json!(sub);
    }
    ResponseTemplate::new(status).set_body_json(json!({ "error": error }))
}

fn dot_arg(fields: &str, name: &str) -> Option<String> {
    let marker = format!(".{name}(");
    let start = fields.find(&marker)? + marker.len();
    let rest = &fields[start..];
    let end = rest.find(')')?;
    Some(rest[..end].to_owned())
}

fn query(request: &Request, name: &str) -> Option<String> {
    request
        .url
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

fn paged(request: &Request, items: &[Value], page_size: Option<usize>) -> ResponseTemplate {
    let limit = query(request, "limit")
        .and_then(|l| l.parse::<usize>().ok())
        .unwrap_or(25);
    let size = page_size.unwrap_or(limit).clamp(1, limit.max(1));
    let start = query(request, "after")
        .and_then(|a| a.strip_prefix("cursor-")?.parse::<usize>().ok())
        .unwrap_or(0)
        .min(items.len());
    let end = (start + size).min(items.len());
    let mut paging = json!({ "cursors": { "before": format!("cursor-{start}"), "after": format!("cursor-{end}") } });
    if end < items.len() {
        paging["next"] = json!(format!("{}?after=cursor-{end}", request.url.path()));
    }
    ResponseTemplate::new(200).set_body_json(json!({ "data": items[start..end], "paging": paging }))
}

impl Respond for Responder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.state.lock().expect("fake meta state");
        let prefix = format!("/{GRAPH_API_VERSION}/");
        let path = request
            .url
            .path()
            .strip_prefix(&prefix)
            .unwrap_or(request.url.path())
            .trim_end_matches('/')
            .to_owned();
        let label = if request.method.as_str() == "GET" {
            path.clone()
        } else {
            format!("{} {path}", request.method)
        };
        state.requests.push(label);

        if let Some(fault) = state.faults.pop_front() {
            return match fault {
                Fault::Throttle {
                    code,
                    regain_minutes,
                    retry_after_secs,
                } => {
                    let status = if retry_after_secs.is_some() { 429 } else { 400 };
                    let mut response = graph_error(status, code, None, "Rate limit hit (fake)");
                    if let Some(m) = regain_minutes {
                        let usage = json!({ "fake-business": [{
                            "type": "whatsapp_business_management",
                            "call_count": 100, "total_cputime": 10, "total_time": 10,
                            "estimated_time_to_regain_access": m,
                        }]});
                        response =
                            response.insert_header("x-business-use-case-usage", usage.to_string());
                    }
                    if let Some(s) = retry_after_secs {
                        response = response.insert_header("retry-after", s.to_string());
                    }
                    response
                }
                Fault::Status(status) => {
                    ResponseTemplate::new(status).set_body_string("fake failure")
                }
            };
        }

        if path == "oauth/access_token" {
            let app_id = query(request, "client_id").unwrap_or_default();
            let secret = query(request, "client_secret").unwrap_or_default();
            if state.apps.get(&app_id).is_none_or(|s| *s != secret) {
                return graph_error(400, 190, None, "Error validating client secret (fake)");
            }
            let code = query(request, "code").unwrap_or_default();
            let issued = state
                .signup_codes
                .get(&code)
                .is_some_and(|(app, _)| *app == app_id);
            if !issued {
                return graph_error(400, 100, None, "Invalid verification code format (fake)");
            }
            let token = state
                .signup_codes
                .remove(&code)
                .map(|(_, token)| token)
                .unwrap_or_default();
            return ResponseTemplate::new(200)
                .set_body_json(json!({ "access_token": token, "token_type": "bearer" }));
        }

        let bearer = request
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::to_owned);
        // App access token `app_id|app_secret`: only `GET /{app_id}`.
        if let Some((app_id, secret)) = bearer.as_deref().and_then(|b| b.split_once('|')) {
            let known = state.apps.get(app_id).is_some_and(|s| s == secret);
            if !known {
                return graph_error(
                    400,
                    190,
                    None,
                    "Invalid OAuth access token signature (fake)",
                );
            }
            if path != app_id {
                return graph_error(400, 100, Some(33), "Unsupported get request (fake)");
            }
            return ResponseTemplate::new(200)
                .set_body_json(json!({ "id": app_id, "name": "Fake App" }));
        }
        let Some(token) = bearer.and_then(|b| state.tokens.get(&b).cloned()) else {
            return graph_error(400, 190, None, "Invalid OAuth access token (fake)");
        };
        if !token.valid {
            return graph_error(400, 190, Some(463), "Session has expired (fake)");
        }

        if path == "debug_token" {
            let input = query(request, "input_token").unwrap_or_default();
            let Some(info) = state.tokens.get(&input) else {
                return ResponseTemplate::new(200)
                    .set_body_json(json!({ "data": { "is_valid": false } }));
            };
            let granular: Vec<Value> = info
                .scopes
                .iter()
                .filter(|s| s.starts_with("whatsapp_"))
                .map(|s| match &info.waba_ids {
                    Some(ids) => json!({ "scope": s, "target_ids": ids }),
                    None => json!({ "scope": s }),
                })
                .collect();
            return ResponseTemplate::new(200).set_body_json(json!({ "data": {
                "app_id": info.app_id,
                "type": "SYSTEM_USER",
                "application": "Fake App",
                "is_valid": info.valid,
                "expires_at": 0,
                "scopes": info.scopes,
                "granular_scopes": granular,
                "user_id": "fake-system-user",
            }}));
        }

        let mut parts = path.splitn(2, '/');
        let waba_id = parts.next().unwrap_or_default().to_owned();
        let edge = parts.next();
        let Some(waba) = state
            .wabas
            .get(&waba_id)
            .cloned()
            .filter(|_| token.reaches(&waba_id))
        else {
            return graph_error(
                400,
                100,
                Some(33),
                "Unsupported get request. Object does not exist or cannot be loaded due to missing permissions (fake)",
            );
        };
        if edge.is_none() && request.method.as_str() == "POST" {
            if query(request, "is_enabled_for_insights").as_deref() == Some("true") {
                if let Some(w) = state.wabas.get_mut(&waba_id) {
                    w.insights_enabled = true;
                }
                return ResponseTemplate::new(200)
                    .set_body_json(json!({ "success": true, "id": waba.id }));
            }
            return graph_error(400, 100, None, "Unsupported post request (fake)");
        }
        if edge == Some("template_analytics") {
            // Like real Meta: the edge answers only after the WABA opted in
            // (`is_enabled_for_insights`); before that a permission error.
            if !waba.insights_enabled {
                return graph_error(
                    400,
                    200,
                    None,
                    "Permissions error (fake: template insights not enabled)",
                );
            }
            let start = query(request, "start")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or_default();
            let end = query(request, "end")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or_default();
            let template_ids: Vec<String> = query(request, "template_ids")
                .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
                .map(|ids| {
                    ids.into_iter()
                        .filter_map(|v| match v {
                            Value::String(s) => Some(s),
                            Value::Number(n) => Some(n.to_string()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            state.template_analytics_calls.push(TemplateAnalyticsCall {
                waba_id: waba.id.clone(),
                template_ids: template_ids.clone(),
                start,
                end,
            });
            let groups: Vec<Value> = template_ids
                .iter()
                .filter_map(|id| {
                    let points: Vec<Value> = waba
                        .template_analytics_points
                        .iter()
                        .filter(|p| {
                            let pid = p.get("template_id").and_then(|v| {
                                v.as_str()
                                    .map(str::to_owned)
                                    .or_else(|| v.as_i64().map(|n| n.to_string()))
                            });
                            let ps = p.get("start").and_then(Value::as_i64);
                            pid.as_deref() == Some(id.as_str())
                                && ps.is_some_and(|s| s >= start && s < end)
                        })
                        .map(|p| {
                            json!({
                                "start": p.get("start").cloned().unwrap_or(Value::Null),
                                "end": p.get("end").cloned().unwrap_or(Value::Null),
                                "sent": p.get("sent").cloned().unwrap_or(json!(0)),
                                "delivered": p.get("delivered").cloned().unwrap_or(json!(0)),
                            })
                        })
                        .collect();
                    (!points.is_empty())
                        .then(|| json!({ "template_id": id, "data_points": points }))
                })
                .collect();
            return ResponseTemplate::new(200).set_body_json(json!({
                "data": groups,
                "id": waba.id,
            }));
        }
        if edge.is_none() {
            let fields = query(request, "fields").unwrap_or_default();
            if fields.starts_with("pricing_analytics") {
                let start = dot_arg(&fields, "start")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_default();
                let end = dot_arg(&fields, "end")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_default();
                state.pricing_calls.push(PricingCall {
                    waba_id: waba.id.clone(),
                    start,
                    end,
                    granularity: dot_arg(&fields, "granularity").unwrap_or_default(),
                });
                // Like Meta: answer only the requested [start, end) window.
                let points: Vec<Value> = waba
                    .pricing_points
                    .iter()
                    .filter(|p| {
                        p.get("start")
                            .and_then(Value::as_i64)
                            .is_some_and(|s| s >= start && s < end)
                    })
                    .cloned()
                    .collect();
                return ResponseTemplate::new(200).set_body_json(json!({
                    "pricing_analytics": {
                        "data": [{ "data_points": points }]
                    },
                    "id": waba.id,
                }));
            }
        }
        match edge {
            None => ResponseTemplate::new(200).set_body_json(json!({
                "id": waba.id, "name": waba.name, "currency": waba.currency, "timezone_id": waba.timezone_id,
            })),
            Some("phone_numbers") => paged(request, &waba.phone_numbers, state.page_size),
            Some("message_templates") => paged(request, &waba.templates, state.page_size),
            Some("subscribed_apps") if request.method.as_str() == "POST" => {
                if !token.can_subscribe {
                    return graph_error(400, 200, None, "Permissions error (fake)");
                }
                let apps = state.subscriptions.entry(waba.id.clone()).or_default();
                if !apps.contains(&token.app_id) {
                    apps.push(token.app_id.clone());
                }
                ResponseTemplate::new(200).set_body_json(json!({ "success": true }))
            }
            Some(_) => graph_error(400, 100, None, "Unknown edge (fake)"),
        }
    }
}
