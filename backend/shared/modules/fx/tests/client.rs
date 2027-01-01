//! Seam 3: Frankfurter client (wiremock) and the injectable fake source.

use std::time::Duration;

use infra_fx::{FakeFx, Frankfurter, FxRates};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client(server: &MockServer) -> Frankfurter {
    Frankfurter::new(infra_http::client(Duration::from_secs(5)), server.uri())
}

#[tokio::test]
async fn daily_reads_ecb_rates_from_frankfurter() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/2026-12-27"))
        .and(query_param("from", "EUR"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "amount": 1.0,
            "base": "EUR",
            "date": "2026-12-27",
            "rates": { "USD": 1.1, "GBP": 0.85, "JPY": 170.25 },
        })))
        .mount(&server)
        .await;

    let got = client(&server).daily("2026-12-27").await.unwrap();
    assert_eq!(got.date, "2026-12-27");
    assert_eq!(got.rates.get("USD").map(String::as_str), Some("1.1"));
    assert_eq!(got.rates.get("GBP").map(String::as_str), Some("0.85"));
    assert_eq!(got.rates.get("JPY").map(String::as_str), Some("170.25"));
}

#[tokio::test]
async fn daily_keeps_the_source_date_on_a_weekend_answer() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/2026-12-28"))
        .and(query_param("from", "EUR"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "base": "EUR", "date": "2026-12-26", "rates": { "USD": 1.1 },
        })))
        .mount(&server)
        .await;
    let got = client(&server).daily("2026-12-28").await.unwrap();
    assert_eq!(got.date, "2026-12-26");
    assert_eq!(got.rates.get("USD").map(String::as_str), Some("1.1"));
}

#[tokio::test]
async fn daily_rejects_http_errors_bad_bodies_and_bad_dates() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/2026-12-27"))
        .respond_with(ResponseTemplate::new(503).set_body_string("down"))
        .mount(&server)
        .await;
    let err = client(&server).daily("2026-12-27").await.unwrap_err();
    assert!(matches!(err, infra_fx::Error::Unavailable(_)), "{err}");

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/2026-12-27"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "base": "USD", "date": "2026-12-27", "rates": { "USD": 1.0 },
        })))
        .mount(&server)
        .await;
    let err = client(&server).daily("2026-12-27").await.unwrap_err();
    assert!(matches!(err, infra_fx::Error::Decode(_)), "{err}");

    let err = client(&server).daily("27-12-2026").await.unwrap_err();
    assert!(matches!(err, infra_fx::Error::Decode(_)), "{err}");
    let err = client(&server).daily("2026-02-30").await.unwrap_err();
    assert!(matches!(err, infra_fx::Error::Decode(_)), "{err}");
}

#[tokio::test]
async fn fake_source_answers_injected_rates_and_records_calls() {
    let fake = FakeFx::new();
    fake.set_rates("2026-12-27", &[("USD", "1.1"), ("GBP", "0.85")]);
    let got = fake.daily("2026-12-27").await.unwrap();
    assert_eq!(got.date, "2026-12-27");
    assert_eq!(got.rates.get("USD").map(String::as_str), Some("1.1"));
    assert_eq!(fake.calls(), vec!["2026-12-27"]);
    assert!(fake.daily("2026-12-28").await.is_err());
    fake.fail_next(1);
    fake.set_rates("2026-12-29", &[("USD", "1.2")]);
    assert!(matches!(
        fake.daily("2026-12-29").await,
        Err(infra_fx::Error::Unavailable(_))
    ));

    fake.set_rates_with_source_date("2026-12-30", "2026-12-28", &[("USD", "1.2")]);
    let weekend = fake.daily("2026-12-30").await.unwrap();
    assert_eq!(weekend.date, "2026-12-28");
}
