//! Seam 1: public pre-sign-up email check (disposable-email blocklist). The
//! `auth` applies the same list before sending a code.

mod common;

use common::app;
use serde_json::json;

#[tokio::test]
async fn regular_email_is_allowed() {
    for email in ["ann@acme.example", "ops@gmail.com", "x@outlook.com"] {
        let res = app()
            .post("/workspace/email-check", None, json!({"email": email}))
            .await;
        assert_eq!(res.status, 200, "{email}");
        assert_eq!(res.body, json!({"allowed": true}));
    }
}

#[tokio::test]
async fn disposable_email_is_403_with_stable_code() {
    for email in [
        "a@mailinator.com",
        "B@10MinuteMail.com",
        "c@sub.mailinator.com",
        " d@guerrillamail.com ",
    ] {
        let res = app()
            .post("/workspace/email-check", None, json!({"email": email}))
            .await;
        assert_eq!(res.status, 403, "{email}");
        assert_eq!(res.body, json!({"code": "disposable_email"}));
    }
}

#[tokio::test]
async fn malformed_email_is_422() {
    for email in ["", "no-at-sign", "a@", "@b.com"] {
        let res = app()
            .post("/workspace/email-check", None, json!({"email": email}))
            .await;
        assert_eq!(res.status, 422, "{email}");
        assert_eq!(res.body, json!({"code": "invalid_email"}));
    }
}
