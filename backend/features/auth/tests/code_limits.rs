//! Seam 1: email code limits. A code works only in the browser that asked
//! for it (Login Attempt cookie), strangers cannot lock it, a Known Device
//! keeps its own request budget, and other browsers share a per-email
//! budget (hour + day) that bounds brute force (`docs/runbooks/auth.md`).

mod common;

use common::{Browser, app};
use serde_json::json;

const ANN: &str = "ann@acme.example";

fn wrong(code: &str) -> &'static str {
    if code == "000000" { "111111" } else { "000000" }
}

#[tokio::test]
async fn a_code_works_only_in_the_browser_that_asked_for_it() {
    let app = app();
    let res = app.request_code(ANN).await;
    let cookie = res.cookie_header("saas_template_login").unwrap();
    for attr in [
        "Path=/auth/verify-code",
        "Max-Age=600",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
    ] {
        assert!(cookie.contains(attr), "{cookie} lacks {attr}");
    }
    let code = app.last_code(ANN);

    let other = Browser::new();
    let res = app.verify_in(&other, ANN, &code).await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "code_expired"}));

    let res = app.verify(ANN, &code).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    assert!(
        app.browser.get("saas_template_login").is_none(),
        "attempt cookie cleared"
    );
}

#[tokio::test]
async fn a_stranger_cannot_lock_the_users_code() {
    let app = app();
    app.request_code(ANN).await;
    let code = app.last_code(ANN);

    // Guesses without the user's attempt cookie are not even counted.
    let stranger = Browser::new();
    for _ in 0..10 {
        let res = app.verify_in(&stranger, ANN, wrong(&code)).await;
        assert_eq!(res.body, json!({"code": "code_expired"}));
    }
    // The stranger's own code for the same email is separate: burning it
    // does not touch the user's code.
    app.request_code_in(&stranger, ANN).await;
    for _ in 0..5 {
        app.verify_in(&stranger, ANN, "999999").await;
    }
    let res = app.verify_in(&stranger, ANN, "999999").await;
    assert_eq!(res.body, json!({"code": "too_many_attempts"}));

    let res = app.verify(ANN, &code).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
}

#[tokio::test]
async fn a_stranger_flooding_code_requests_does_not_lock_out_a_known_device() {
    let app = app();
    let (res, _) = app.sign_in(ANN).await;
    let device = res.cookie_header("saas_template_device").unwrap();
    for attr in [
        "Path=/auth/request-code",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
    ] {
        assert!(device.contains(attr), "{device} lacks {attr}");
    }
    app.clock.advance(3600);

    // Unknown browsers share the per-email budget (5 per hour).
    for _ in 0..5 {
        assert_eq!(app.request_code_in(&Browser::new(), ANN).await.status, 202);
    }
    let res = app.request_code_in(&Browser::new(), ANN).await;
    assert_eq!(res.status, 429);
    assert_eq!(res.body, json!({"code": "rate_limited"}));

    // The user's usual browser still gets a code and signs in.
    assert_eq!(app.request_code(ANN).await.status, 202);
    let res = app.verify(ANN, &app.last_code(ANN)).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
}

#[tokio::test]
async fn unknown_browsers_get_at_most_ten_codes_per_email_per_day() {
    let app = app();
    let mut sent = 0;
    for _ in 0..4 {
        for _ in 0..6 {
            if app.request_code_in(&Browser::new(), ANN).await.status == 202 {
                sent += 1;
            }
        }
        app.clock.advance(3600);
    }
    // At most 10 codes x 5 entries = 50 guesses per email per day.
    assert_eq!(sent, 10);
    let res = app.request_code_in(&Browser::new(), ANN).await;
    assert_eq!(res.status, 429);
    assert!(res.retry_after.is_some());
    app.clock.advance(86_400);
    assert_eq!(app.request_code_in(&Browser::new(), ANN).await.status, 202);
}

#[tokio::test]
async fn a_device_cookie_counts_only_for_its_own_email() {
    let app = app();
    app.sign_in(ANN).await;
    let bob = "bob@acme.example";
    // Same browser, other email: the shared per-email budget applies.
    for _ in 0..5 {
        assert_eq!(app.request_code(bob).await.status, 202);
    }
    assert_eq!(app.request_code(bob).await.status, 429);
    // A forged or edited device cookie is just unknown.
    let forged = Browser::new();
    let real = app.browser.get("saas_template_device").unwrap();
    let (id, _) = real.split_once('.').unwrap();
    forged.set(
        "saas_template_device",
        &format!("{id}.AAAA"),
        "/auth/request-code",
    );
    for _ in 0..5 {
        app.request_code_in(&forged, ANN).await;
    }
    assert_eq!(app.request_code_in(&forged, ANN).await.status, 429);
    // The real one still works.
    assert_eq!(app.request_code(ANN).await.status, 202);
}

#[tokio::test]
async fn odd_addresses_are_refused_before_any_mail_or_storage() {
    let app = app();
    let long = format!("{}@acme.example", "a".repeat(250));
    for bad in [
        "a@acme.example,b@other.example",
        "a@acme.example;b@other.example",
        "a b@acme.example",
        "a@acme.example\r\nBcc: b@other.example",
        "\"a\"@acme.example",
        "<a@acme.example>",
        "Ann <a@acme.example>",
        "a..b@acme.example",
        ".a@acme.example",
        "a@-acme.example",
        "a@acme..example",
        "ä@acme.example",
        long.as_str(),
    ] {
        let res = app.request_code(bad).await;
        assert_eq!(res.status, 422, "{bad:?}");
        assert_eq!(res.body, json!({"code": "invalid_email"}));
    }
    assert!(app.mail.sent().is_empty());
    // None of them used up the per-IP budget (20 per hour).
    for i in 0..20 {
        let ok = format!("first.last+{i}@sub.acme.example");
        assert_eq!(app.request_code(&ok).await.status, 202, "{ok}");
    }
}

#[tokio::test]
async fn an_overlong_locale_falls_back_to_english() {
    let app = app();
    let res = app
        .post(
            "/auth/request-code",
            json!({"email": ANN, "locale": "vi".repeat(500)}),
        )
        .await;
    assert_eq!(res.status, 202);
    let (_, body) = app.mails_to(ANN).pop().unwrap();
    assert!(body.contains("10 minutes"), "{body}");
}
