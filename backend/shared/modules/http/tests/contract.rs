//! Seam 3: what every caller of the shared client relies on.

use std::time::Duration;

use wiremock::matchers::{header_regex, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn sends_our_user_agent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ua"))
        .and(header_regex("user-agent", "^waba-watchdog/"))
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

#[test]
fn public_addresses_only() {
    let public = [
        "8.8.8.8",
        "1.1.1.1",
        "172.32.0.1",
        "100.128.0.1",
        "2606:4700:4700::1111",
        "::ffff:8.8.8.8",
        "64:ff9b::808:808",
    ];
    let blocked = [
        "0.0.0.0",
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "fd00:ec2::254",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "64:ff9b::a00:1",
        "2002:a00:1::",
    ];
    for ip in public {
        assert!(infra_http::is_public_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in blocked {
        assert!(!infra_http::is_public_ip(ip.parse().unwrap()), "{ip}");
    }
}

#[tokio::test]
async fn public_client_refuses_plain_http_and_names_of_internal_addresses() {
    let client = infra_http::public_client(Duration::from_secs(2));
    // http:// is refused before any connect.
    assert!(client.get("http://example.com/").send().await.is_err());
    // `localhost` resolves to loopback: refused by the resolver.
    let err = client
        .get("https://localhost:9/hook")
        .send()
        .await
        .unwrap_err();
    assert!(err.is_connect(), "{err:?}");
}

#[tokio::test]
async fn public_client_refuses_a_local_server() {
    let server = MockServer::start().await;
    Mock::given(path("/hook"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let url = server
        .uri()
        .replace("http://127.0.0.1", "https://localhost");
    let res = infra_http::public_client(Duration::from_secs(2))
        .post(format!("{url}/hook"))
        .send()
        .await;
    assert!(res.is_err());
}
