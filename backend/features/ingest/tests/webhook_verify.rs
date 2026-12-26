//! Seam 1: Meta webhook GET verification through the `ingest` router.

use infra_runtime::testing::get;
use ingest::config::Config;

const TOKEN: &str = "test-verify-token";

fn app() -> axum::Router {
    ingest::app(Config {
        verify_token: TOKEN.to_owned(),
    })
}

#[tokio::test]
async fn echoes_challenge_when_mode_is_subscribe_and_token_matches() {
    let res = get(
        app(),
        "/webhook?hub.mode=subscribe&hub.verify_token=test-verify-token&hub.challenge=1158201444",
    )
    .await;

    assert_eq!(res.status, 200);
    assert_eq!(res.body, "1158201444");
}

#[tokio::test]
async fn rejects_with_403_when_token_does_not_match() {
    let res = get(
        app(),
        "/webhook?hub.mode=subscribe&hub.verify_token=wrong&hub.challenge=1158201444",
    )
    .await;

    assert_eq!(res.status, 403);
    assert_eq!(res.body, "");
}

#[tokio::test]
async fn rejects_with_403_when_mode_is_not_subscribe() {
    let res = get(
        app(),
        "/webhook?hub.mode=unsubscribe&hub.verify_token=test-verify-token&hub.challenge=1158201444",
    )
    .await;

    assert_eq!(res.status, 403);
}

#[tokio::test]
async fn rejects_with_403_when_parameters_are_missing() {
    let res = get(app(), "/webhook?hub.challenge=1158201444").await;

    assert_eq!(res.status, 403);
}

#[tokio::test]
async fn rejects_everything_when_configured_token_is_empty() {
    let app = ingest::app(Config {
        verify_token: String::new(),
    });

    let res = get(
        app,
        "/webhook?hub.mode=subscribe&hub.verify_token=&hub.challenge=1158201444",
    )
    .await;

    assert_eq!(res.status, 403);
}
