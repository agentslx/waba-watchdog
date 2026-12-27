//! Seam 3: what every caller of the shared client relies on.

use std::time::Duration;

use wiremock::matchers::{header_regex, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn sends_our_user_agent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ua"))
        .and(header_regex("user-agent", "^saas-template/"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let res = infra_http::client(infra_http::DEFAULT_TIMEOUT)
        .get(format!("{}/ua", server.uri()))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn never_follows_redirects() {
    let server = MockServer::start().await;
    Mock::given(path("/from"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "/to"))
        .mount(&server)
        .await;
    Mock::given(path("/to"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let res = infra_http::client(infra_http::DEFAULT_TIMEOUT)
        .get(format!("{}/from", server.uri()))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 302);
}

#[tokio::test]
async fn times_out() {
    let server = MockServer::start().await;
    Mock::given(path("/slow"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(500)))
        .mount(&server)
        .await;
    let err = infra_http::client(Duration::from_millis(50))
        .get(format!("{}/slow", server.uri()))
        .send()
        .await
        .unwrap_err();
    assert!(err.is_timeout());
}
