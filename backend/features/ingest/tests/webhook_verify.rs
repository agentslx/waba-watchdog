//! Seam 1: Meta webhook GET verification, per Meta App Connection.

mod common;

use common::Harness;
use infra_runtime::testing::get;

fn verify_uri(connection_id: &str, mode: &str, token: &str) -> String {
    format!(
        "/webhooks/meta/{connection_id}?hub.mode={mode}&hub.verify_token={token}&hub.challenge=1158201444"
    )
}

#[tokio::test]
async fn echoes_challenge_when_token_matches_the_connection() {
    let h = Harness::new().await;

    let res = get(
        h.app(),
        &verify_uri(&h.connection_id, "subscribe", &h.verify_token),
    )
    .await;

    assert_eq!(res.status, 200);
    assert_eq!(res.body, "1158201444");
}

#[tokio::test]
async fn rejects_with_403_when_token_does_not_match() {
    let h = Harness::new().await;

    let res = get(h.app(), &verify_uri(&h.connection_id, "subscribe", "wrong")).await;

    assert_eq!(res.status, 403);
    assert_eq!(res.body, "");
}

#[tokio::test]
async fn rejects_another_connections_token() {
    let h = Harness::new().await;
    let (_, other_token) = h.add_connection("fake-other-secret").await;

    let res = get(
        h.app(),
        &verify_uri(&h.connection_id, "subscribe", &other_token),
    )
    .await;

    assert_eq!(res.status, 403);
}

#[tokio::test]
async fn rejects_with_403_when_mode_is_not_subscribe() {
    let h = Harness::new().await;

    let res = get(
        h.app(),
        &verify_uri(&h.connection_id, "unsubscribe", &h.verify_token),
    )
    .await;

    assert_eq!(res.status, 403);
}

#[tokio::test]
async fn rejects_with_403_when_parameters_are_missing() {
    let h = Harness::new().await;

    let res = get(
        h.app(),
        &format!(
            "/webhooks/meta/{}?hub.challenge=1158201444",
            h.connection_id
        ),
    )
    .await;

    assert_eq!(res.status, 403);
}

#[tokio::test]
async fn unknown_connection_is_404() {
    let h = Harness::new().await;

    let res = get(
        h.app(),
        &verify_uri("no-such-connection", "subscribe", &h.verify_token),
    )
    .await;

    assert_eq!(res.status, 404);
}
