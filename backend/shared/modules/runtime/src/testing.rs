//! Seam-1 test helpers: send a request through a feature's `Router` in memory
//! (no socket, no Lambda) and read the response back.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// A fully read response.
#[derive(Debug)]
pub struct TestResponse {
    pub status: StatusCode,
    pub body: String,
}

/// Sends any request through the router.
pub async fn send(router: Router, request: Request<Body>) -> TestResponse {
    let response = router.oneshot(request).await.expect("router is infallible");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("read response body")
        .to_bytes();
    TestResponse {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// Sends `GET <uri>` through the router.
pub async fn get(router: Router, uri: &str) -> TestResponse {
    let request = Request::get(uri)
        .body(Body::empty())
        .expect("valid request");
    send(router, request).await
}
