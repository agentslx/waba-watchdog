//! Dev-only CORS layer: env rules and the headers it sets.

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::routing::get;
use infra_runtime::dev_cors::{DEV_CORS_ENV, from_vars, parse_origins};
use tower::ServiceExt;

const APP: &str = "http://localhost:3000";

fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |name| {
        pairs
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.to_string())
    }
}

#[test]
fn parses_exact_origins_and_drops_trailing_slash() {
    let origins = parse_origins(" http://localhost:3000/, https://app.example:8443 ,").unwrap();
    assert_eq!(
        origins,
        ["http://localhost:3000", "https://app.example:8443"]
    );
}

#[test]
fn invalid_origin_fails_fast() {
    for bad in [
        "*",
        "localhost:3000",
        "ftp://x.example",
        "http://x.example/path",
        "http://x.example?q=1",
        "http://user@x.example",
        "http://",
    ] {
        assert!(
            parse_origins(&format!("{APP},{bad}")).is_err(),
            "{bad} accepted"
        );
    }
}

#[test]
fn unset_means_no_layer() {
    assert!(from_vars(vars(&[]), false).unwrap().is_none());
    assert!(
        from_vars(vars(&[(DEV_CORS_ENV, " ")]), false)
            .unwrap()
            .is_none()
    );
}

#[test]
fn refused_in_prod_and_on_lambda() {
    assert!(from_vars(vars(&[(DEV_CORS_ENV, APP), ("APP_ENV", "prod")]), false).is_err());
    assert!(from_vars(vars(&[(DEV_CORS_ENV, APP)]), true).is_err());
    assert!(
        from_vars(vars(&[(DEV_CORS_ENV, APP)]), false)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn preflight_allows_listed_origin_only() {
    let cors = from_vars(vars(&[(DEV_CORS_ENV, APP)]), false)
        .unwrap()
        .unwrap();
    let router = Router::new()
        .route("/x", get(|| async { "ok" }))
        .layer(cors);
    let preflight = |origin: &'static str| {
        Request::builder()
            .method("OPTIONS")
            .uri("/x")
            .header("origin", origin)
            .header("access-control-request-method", "PATCH")
            .body(Body::empty())
            .unwrap()
    };
    let res = router.clone().oneshot(preflight(APP)).await.unwrap();
    let h = res.headers();
    assert_eq!(h["access-control-allow-origin"], APP);
    assert_eq!(h["access-control-allow-credentials"], "true");
    assert!(
        h["access-control-allow-methods"]
            .to_str()
            .unwrap()
            .contains("PATCH")
    );
    let res = router
        .oneshot(preflight("http://evil.example"))
        .await
        .unwrap();
    assert!(res.headers().get("access-control-allow-origin").is_none());
}
