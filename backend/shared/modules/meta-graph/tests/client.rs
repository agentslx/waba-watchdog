//! Seam 3: `GraphClient` against the fake Meta server (feature `fake`).
//! Covers what callers rely on: token inspection, WABA reads, paging,
//! error classes, and rate-limit handling (retry, backoff, give up).

use std::time::Duration;

use infra_meta_graph::fake::{DEFAULT_APP_ID, FakeMeta, FakeToken, FakeWaba};
use infra_meta_graph::throttle::{RetryPolicy, wait_hint};
use infra_meta_graph::{Error, GraphClient, SCOPE_MANAGEMENT, SCOPE_MESSAGING};
use serde_json::json;

const TOKEN: &str = "fake-system-user-token-1234";

async fn setup() -> (FakeMeta, GraphClient) {
    let meta = FakeMeta::start().await;
    meta.add_waba(
        FakeWaba::new("1001", "Acme Support", "EUR")
            .phone("2001", "+1 555-0100", "Acme", "GREEN")
            .template("3001", "order_update", "en_US", "APPROVED", "UTILITY"),
    );
    meta.add_waba(FakeWaba::new("1002", "Other", "USD"));
    meta.add_token(TOKEN, FakeToken::read_only(&["1001"]));
    let graph = GraphClient::new(
        infra_http::client(infra_http::DEFAULT_TIMEOUT),
        meta.base_url(),
    )
    .with_retry(RetryPolicy::fast());
    (meta, graph)
}

#[tokio::test]
async fn debug_token_lists_scopes_and_waba_ids() {
    let (meta, graph) = setup().await;
    meta.add_token(
        "both",
        FakeToken::read_only(&["1002", "1001"]).with_messaging(),
    );

    let info = graph.debug_token(TOKEN).await.unwrap();
    assert!(info.is_valid);
    assert!(info.has_scope(SCOPE_MANAGEMENT));
    assert!(!info.has_scope(SCOPE_MESSAGING));
    assert_eq!(info.waba_ids(), vec!["1001".to_owned()]);

    let both = graph.debug_token("both").await.unwrap();
    assert!(both.has_scope(SCOPE_MESSAGING));
    assert_eq!(both.waba_ids(), vec!["1001".to_owned(), "1002".to_owned()]);
}

#[tokio::test]
async fn unknown_or_expired_token_is_invalid_token() {
    let (meta, graph) = setup().await;
    assert!(matches!(
        graph.debug_token("nope").await,
        Err(Error::InvalidToken)
    ));
    meta.revoke_token(TOKEN);
    assert!(matches!(
        graph.waba(TOKEN, "1001").await,
        Err(Error::InvalidToken)
    ));
}

#[tokio::test]
async fn reads_waba_phone_numbers_and_templates() {
    let (_meta, graph) = setup().await;
    let waba = graph.waba(TOKEN, "1001").await.unwrap();
    assert_eq!(waba.id, "1001");
    assert_eq!(waba.name.as_deref(), Some("Acme Support"));
    assert_eq!(waba.currency.as_deref(), Some("EUR"));

    let phones = graph.phone_numbers(TOKEN, "1001").await.unwrap();
    assert_eq!(phones.len(), 1);
    assert_eq!(phones[0].id, "2001");
    assert_eq!(phones[0].quality_rating.as_deref(), Some("GREEN"));

    let templates = graph.message_templates(TOKEN, "1001").await.unwrap();
    assert_eq!(templates[0].name, "order_update");
    assert_eq!(templates[0].category.as_deref(), Some("UTILITY"));
}

#[tokio::test]
async fn templates_carry_reclassification_fields_and_components() {
    let (meta, graph) = setup().await;
    meta.update_template(
        "1001",
        "3001",
        serde_json::json!({
            "correct_category": "MARKETING",
            "components": [{"type": "BODY", "text": "Your order {{1}} shipped"}],
        }),
    );
    let t = &graph.message_templates(TOKEN, "1001").await.unwrap()[0];
    assert_eq!(t.id, "3001");
    assert_eq!(t.correct_category.as_deref(), Some("MARKETING"));
    assert_eq!(t.previous_category, None);
    assert_eq!(
        t.components.as_ref().unwrap()[0]["text"],
        "Your order {{1}} shipped"
    );
}

#[tokio::test]
async fn waba_outside_the_token_is_not_found() {
    let (_meta, graph) = setup().await;
    assert!(matches!(
        graph.waba(TOKEN, "1002").await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        graph.waba(TOKEN, "9999").await,
        Err(Error::NotFound)
    ));
}

#[tokio::test]
async fn follows_every_page() {
    let (meta, graph) = setup().await;
    meta.add_waba(FakeWaba::new("1003", "Big", "USD").many_templates(7));
    meta.add_token("big", FakeToken::read_only(&["1003"]));
    meta.page_size(3);

    let templates = graph.message_templates("big", "1003").await.unwrap();
    assert_eq!(templates.len(), 7);
    let ids: std::collections::HashSet<_> = templates.iter().map(|t| t.id.clone()).collect();
    assert_eq!(ids.len(), 7, "no page read twice");
    let calls = meta
        .requests()
        .iter()
        .filter(|p| *p == "1003/message_templates")
        .count();
    assert_eq!(calls, 3);
}

#[tokio::test]
async fn retries_a_throttled_answer_then_succeeds() {
    let (meta, graph) = setup().await;
    meta.throttle_next(2, 80008, None);
    let waba = graph.waba(TOKEN, "1001").await.unwrap();
    assert_eq!(waba.id, "1001");
    assert_eq!(meta.requests().len(), 3);
}

#[tokio::test]
async fn retries_transient_server_errors() {
    let (meta, graph) = setup().await;
    meta.fail_next(1, 503);
    assert!(graph.waba(TOKEN, "1001").await.is_ok());
}

#[tokio::test]
async fn gives_up_after_max_attempts_with_rate_limited() {
    let (meta, graph) = setup().await;
    meta.throttle_next(5, 4, None);
    let err = graph.waba(TOKEN, "1001").await.unwrap_err();
    assert!(matches!(err, Error::RateLimited { .. }), "{err:?}");
    assert_eq!(meta.requests().len(), 3, "max_attempts tries");
}

#[tokio::test]
async fn does_not_sleep_a_long_wait_meta_asks_for() {
    let (meta, graph) = setup().await;
    // Meta: regain access in 5 minutes. Longer than max_wait: fail at once.
    meta.throttle_next(1, 80008, Some(5));
    let err = graph.waba(TOKEN, "1001").await.unwrap_err();
    match err {
        Error::RateLimited { retry_after } => {
            assert_eq!(retry_after, Some(Duration::from_secs(300)))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(meta.requests().len(), 1);
}

#[tokio::test]
async fn honors_retry_after_on_http_429() {
    let (meta, graph) = setup().await;
    meta.too_many_requests_next(1, 60);
    let err = graph.waba(TOKEN, "1001").await.unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { retry_after: Some(d) } if d == Duration::from_secs(60))
    );

    // A short Retry-After within the policy is waited out.
    let patient = graph.clone().with_retry(RetryPolicy {
        max_attempts: 2,
        base_delay: Duration::from_millis(1),
        max_wait: Duration::from_secs(2),
    });
    meta.too_many_requests_next(1, 1);
    assert!(patient.waba(TOKEN, "1001").await.is_ok());
}

#[tokio::test]
async fn errors_never_carry_the_token() {
    let (meta, graph) = setup().await;
    meta.fail_next(5, 500);
    let err = graph.debug_token(TOKEN).await.unwrap_err();
    assert!(!err.to_string().contains(TOKEN));
    assert!(!format!("{err:?}").contains(TOKEN));
}

#[test]
fn backoff_grows_and_respects_max_wait() {
    let policy = RetryPolicy {
        max_attempts: 4,
        base_delay: Duration::from_millis(100),
        max_wait: Duration::from_millis(300),
    };
    assert_eq!(policy.next_wait(1, None), Some(Duration::from_millis(100)));
    assert_eq!(policy.next_wait(2, None), Some(Duration::from_millis(200)));
    assert_eq!(policy.next_wait(3, None), None, "400 ms > max_wait");
    assert_eq!(policy.next_wait(4, None), None, "no tries left");
    assert_eq!(
        policy.next_wait(1, Some(Duration::from_millis(250))),
        Some(Duration::from_millis(250))
    );
}

#[test]
fn wait_hint_takes_the_longest_of_both_headers() {
    let usage = r#"{"123":[{"type":"whatsapp_business_management","call_count":100,"estimated_time_to_regain_access":2}],
                   "456":[{"type":"whatsapp_business_management","estimated_time_to_regain_access":0}]}"#;
    assert_eq!(wait_hint(None, Some(usage)), Some(Duration::from_secs(120)));
    assert_eq!(
        wait_hint(Some("30"), Some(usage)),
        Some(Duration::from_secs(120))
    );
    assert_eq!(wait_hint(Some("30"), None), Some(Duration::from_secs(30)));
    assert_eq!(wait_hint(Some("soon"), Some("not json")), None);
}

#[tokio::test]
async fn subscribe_app_subscribes_the_tokens_app_to_the_waba() {
    let (meta, graph) = setup().await;
    meta.add_token("other-app", FakeToken::read_only(&["1001"]).for_app("4002"));

    graph.subscribe_app(TOKEN, "1001").await.unwrap();
    graph.subscribe_app(TOKEN, "1001").await.unwrap();
    graph.subscribe_app("other-app", "1001").await.unwrap();

    assert_eq!(
        meta.subscribed_apps("1001"),
        vec![DEFAULT_APP_ID.to_owned(), "4002".to_owned()]
    );
    assert!(
        meta.requests()
            .contains(&"POST 1001/subscribed_apps".to_owned())
    );
    let info = graph.debug_token("other-app").await.unwrap();
    assert_eq!(info.app_id.as_deref(), Some("4002"));
}

#[tokio::test]
async fn subscribe_app_without_permission_or_access_fails() {
    let (meta, graph) = setup().await;
    meta.add_token("no-sub", FakeToken::read_only(&["1001"]).cannot_subscribe());

    assert!(matches!(
        graph.subscribe_app("no-sub", "1001").await,
        Err(Error::PermissionDenied { code: 200 })
    ));
    assert!(matches!(
        graph.subscribe_app(TOKEN, "1002").await,
        Err(Error::NotFound)
    ));
    assert!(meta.subscribed_apps("1001").is_empty());
}

#[tokio::test]
async fn check_app_secret_accepts_only_the_apps_own_secret() {
    let (meta, graph) = setup().await;
    meta.add_app("4001", "fake-app-secret-4001");

    graph
        .check_app_secret("4001", "fake-app-secret-4001")
        .await
        .unwrap();
    assert!(matches!(
        graph.check_app_secret("4001", "wrong-secret-000000").await,
        Err(Error::InvalidToken)
    ));
    assert!(matches!(
        graph.check_app_secret("4999", "fake-app-secret-4001").await,
        Err(Error::InvalidToken)
    ));
}

#[tokio::test]
async fn exchange_code_returns_the_business_token_once() {
    let (meta, graph) = setup().await;
    meta.add_app("4001", "fake-product-app-secret");
    meta.add_token(
        "fake-business-token-0001",
        FakeToken::read_only(&["1001"]).for_app("4001"),
    );
    meta.add_signup_code("fake-code-1", "4001", "fake-business-token-0001");

    let token = graph
        .exchange_code("4001", "fake-product-app-secret", "fake-code-1")
        .await
        .unwrap();
    assert_eq!(token, "fake-business-token-0001");
    assert_eq!(meta.requests()[0], "oauth/access_token");
    // Codes are single use.
    assert!(matches!(
        graph
            .exchange_code("4001", "fake-product-app-secret", "fake-code-1")
            .await,
        Err(Error::InvalidCode)
    ));
}

#[tokio::test]
async fn exchange_code_refuses_a_wrong_secret_app_or_code() {
    let (meta, graph) = setup().await;
    meta.add_app("4001", "fake-product-app-secret");
    meta.add_app("4002", "fake-other-app-secret");
    meta.add_token("fake-business-token-0002", FakeToken::read_only(&["1001"]));
    meta.add_signup_code("fake-code-2", "4001", "fake-business-token-0002");

    assert!(matches!(
        graph
            .exchange_code("4001", "wrong-secret", "fake-code-2")
            .await,
        Err(Error::InvalidToken)
    ));
    // A code issued to another app.
    assert!(matches!(
        graph
            .exchange_code("4002", "fake-other-app-secret", "fake-code-2")
            .await,
        Err(Error::InvalidCode)
    ));
    let err = graph
        .exchange_code("4001", "fake-product-app-secret", "unknown")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidCode));
    assert!(!err.to_string().contains("fake-product-app-secret"));
    // The code was not used up by the failed tries.
    graph
        .exchange_code("4001", "fake-product-app-secret", "fake-code-2")
        .await
        .unwrap();
}

#[tokio::test]
async fn pricing_analytics_requests_half_hour_and_keeps_cost_when_returned() {
    let meta = FakeMeta::start().await;
    meta.add_waba(
        FakeWaba::new("1001", "Acme Support", "EUR").pricing_points(vec![
            json!({
                "start": 1749193200, "country": "BR", "pricing_type": "REGULAR",
                "pricing_category": "MARKETING", "volume": 10, "cost": 5.25
            }),
            json!({
                "start": 1749193200, "country": "BR", "pricing_type": "REGULAR",
                "pricing_category": "UTILITY", "volume": 4
            }),
            // Outside the requested [start, end) window: Meta does not return it.
            json!({
                "start": 1749200400, "country": "BR", "pricing_type": "REGULAR",
                "pricing_category": "MARKETING", "volume": 99, "cost": 9.99
            }),
        ]),
    );
    meta.add_token(TOKEN, FakeToken::read_only(&["1001"]));
    let graph = GraphClient::new(
        infra_http::client(infra_http::DEFAULT_TIMEOUT),
        meta.base_url(),
    )
    .with_retry(RetryPolicy::fast());

    let points = graph
        .pricing_analytics(TOKEN, "1001", 1749193200, 1749200400)
        .await
        .unwrap();
    assert_eq!(points.len(), 2);
    assert_eq!(points[0].volume, 10);
    assert_eq!(points[0].cost_micros, Some(5_250_000));
    assert_eq!(points[0].country.as_deref(), Some("BR"));
    assert_eq!(points[1].volume, 4);
    assert_eq!(points[1].cost_micros, None);

    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].waba_id, "1001");
    assert_eq!(calls[0].start, 1749193200);
    assert_eq!(calls[0].end, 1749200400);
    assert_eq!(calls[0].granularity, "HALF_HOUR");
}
