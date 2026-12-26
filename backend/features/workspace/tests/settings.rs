//! Seam 1: Workspace settings (timezone, Workspace Currency, onboarding) and
//! the per-user UI language.

mod common;

use common::{ANN, BEN, app};
use serde_json::json;

#[tokio::test]
async fn owner_updates_timezone_currency_and_completes_onboarding() {
    let app = app();
    let res = app
        .patch(
            "/workspace",
            Some(ANN),
            json!({"timezone": "Asia/Ho_Chi_Minh", "currency": "vnd", "onboarding_completed": true}),
        )
        .await;

    assert_eq!(res.status, 200);
    assert_eq!(res.body["workspace"]["timezone"], "Asia/Ho_Chi_Minh");
    assert_eq!(res.body["workspace"]["currency"], "VND");
    assert_eq!(res.body["workspace"]["onboarding_completed"], true);

    let again = app.get("/workspace", Some(ANN)).await;
    assert_eq!(again.body["workspace"], res.body["workspace"]);
}

#[tokio::test]
async fn partial_update_keeps_other_fields() {
    let app = app();
    app.patch("/workspace", Some(ANN), json!({"currency": "BRL"}))
        .await;
    let res = app
        .patch(
            "/workspace",
            Some(ANN),
            json!({"timezone": "America/Sao_Paulo"}),
        )
        .await;

    assert_eq!(res.body["workspace"]["currency"], "BRL");
    assert_eq!(res.body["workspace"]["timezone"], "America/Sao_Paulo");
    assert_eq!(res.body["workspace"]["onboarding_completed"], false);
}

#[tokio::test]
async fn rejects_invalid_timezone() {
    let app = app();
    for tz in ["Mars/Olympus", "", "utc+7", "../../etc/passwd"] {
        let res = app
            .patch("/workspace", Some(ANN), json!({"timezone": tz}))
            .await;
        assert_eq!(res.status, 422, "{tz}");
        assert_eq!(res.body, json!({"code": "invalid_timezone"}));
    }
    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["workspace"]["timezone"],
        "UTC"
    );
}

#[tokio::test]
async fn rejects_invalid_currency() {
    let app = app();
    for cur in ["XYZ", "US", "DOLLAR", "", "XAU"] {
        let res = app
            .patch("/workspace", Some(ANN), json!({"currency": cur}))
            .await;
        assert_eq!(res.status, 422, "{cur}");
        assert_eq!(res.body, json!({"code": "invalid_currency"}));
    }
}

#[tokio::test]
async fn invalid_field_rejects_the_whole_update() {
    let app = app();
    let res = app
        .patch(
            "/workspace",
            Some(ANN),
            json!({"timezone": "Asia/Jakarta", "currency": "nope"}),
        )
        .await;
    assert_eq!(res.status, 422);
    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["workspace"]["timezone"],
        "UTC"
    );
}

#[tokio::test]
async fn rejects_malformed_or_unknown_body() {
    let app = app();
    for body in [json!({"timezone": 7}), json!({"plan": "pro"}), json!([1])] {
        let res = app.patch("/workspace", Some(ANN), body.clone()).await;
        assert_eq!(res.status, 400, "{body}");
        assert_eq!(res.body, json!({"code": "invalid_body"}));
    }
}

#[tokio::test]
async fn language_is_per_user() {
    let app = app();
    let res = app
        .patch("/workspace/me", Some(ANN), json!({"language": "pt-BR"}))
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["user"]["language"], "pt-BR");

    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["user"]["language"],
        "pt-BR"
    );
    assert_eq!(
        app.get("/workspace", Some(BEN)).await.body["user"]["language"],
        json!(null)
    );
}

#[tokio::test]
async fn accepts_all_six_launch_languages_only() {
    let app = app();
    for lang in ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] {
        let res = app
            .patch("/workspace/me", Some(ANN), json!({"language": lang}))
            .await;
        assert_eq!(res.status, 200, "{lang}");
        assert_eq!(res.body["user"]["language"], lang);
    }
    for lang in ["fr", "pt", "EN-us", ""] {
        let res = app
            .patch("/workspace/me", Some(ANN), json!({"language": lang}))
            .await;
        assert_eq!(res.status, 422, "{lang}");
        assert_eq!(res.body, json!({"code": "invalid_language"}));
    }
}
