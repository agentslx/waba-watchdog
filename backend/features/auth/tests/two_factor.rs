//! Seam 1: TOTP two-factor authentication (enrollment, sign-in step 2,
//! replay, limits, recovery codes, regenerate, disable, Google + TOTP).

mod common;

use auth::data::datasources::db_datasource::{TotpRow, totp_key};
use common::oidc::FakeOidc;
use common::totp::code;
use common::{TestApp, app, app_with};
use infra_clock::Clock;
use serde_json::json;

const ANN: &str = "ann@acme.example";

fn token(res: &common::Res) -> String {
    res.body["access_token"].as_str().unwrap().to_owned()
}

async fn status(app: &TestApp, token: &str) -> serde_json::Value {
    let res = app.bearer("GET", "/auth/mfa/totp", token, None).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    res.body
}

/// Signed in (email code) with TOTP enabled: (secret, recovery codes).
async fn enrolled(app: &TestApp) -> (Vec<u8>, Vec<String>) {
    let (secret, codes, _) = app.enroll_totp(ANN).await;
    // Next steps must not reuse the step used for the confirm.
    app.clock.advance(30);
    (secret, codes)
}

/// Full sign-in with TOTP; returns the session response.
async fn sign_in_with_totp(app: &TestApp, secret: &[u8]) -> common::Res {
    let challenge = app.first_factor(ANN).await;
    let res = app
        .mfa_verify(&challenge, &code(secret, app.clock.now()))
        .await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    res
}

#[tokio::test]
async fn enrollment_gives_an_otpauth_uri_and_a_manual_key_then_recovery_codes() {
    let app = app();
    let (res, _) = app.sign_in(ANN).await;
    let token = token(&res);
    assert_eq!(
        status(&app, &token).await,
        json!({"enabled": false, "recovery_codes_left": 0})
    );

    let started = app
        .bearer("POST", "/auth/mfa/totp/enroll", &token, None)
        .await;
    assert_eq!(started.status, 200, "{:?}", started.body);
    let uri = started.body["otpauth_uri"].as_str().unwrap();
    let key = started.body["manual_key"].as_str().unwrap().to_owned();
    assert!(
        uri.starts_with("otpauth://totp/SaaS%20Template:ann%40acme.example?"),
        "{uri}"
    );
    assert!(uri.contains(&format!("secret={key}")));
    assert!(uri.contains("issuer=SaaS%20Template"), "{uri}");
    assert!(key.len() >= 32, "160-bit secret");
    assert_eq!(started.body["expires_in"], 900);

    let secret = common::totp::secret_of(&key);
    let wrong = app
        .bearer(
            "POST",
            "/auth/mfa/totp/confirm",
            &token,
            Some(json!({"code": "000000"})),
        )
        .await;
    assert_eq!(wrong.status, 422);
    assert_eq!(wrong.body, json!({"code": "invalid_code"}));
    // Not on until confirmed.
    assert_eq!(status(&app, &token).await["enabled"], false);

    let ok = app
        .bearer(
            "POST",
            "/auth/mfa/totp/confirm",
            &token,
            Some(json!({"code": code(&secret, app.clock.now())})),
        )
        .await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
    let codes = ok.body["recovery_codes"].as_array().unwrap();
    assert_eq!(codes.len(), 10);
    for c in codes {
        let c = c.as_str().unwrap();
        assert_eq!(c.len(), 11, "{c}");
        assert_eq!(c.as_bytes()[5], b'-');
    }
    assert_eq!(
        status(&app, &token).await,
        json!({"enabled": true, "recovery_codes_left": 10})
    );

    // The secret is never handed out again.
    let again = app
        .bearer("POST", "/auth/mfa/totp/enroll", &token, None)
        .await;
    assert_eq!(again.status, 409);
    assert_eq!(again.body, json!({"code": "mfa_already_enabled"}));
}

#[tokio::test]
async fn secret_and_recovery_codes_are_not_stored_in_plain_text() {
    let app = app();
    let (res, _) = app.sign_in(ANN).await;
    let token = token(&res);
    let started = app
        .bearer("POST", "/auth/mfa/totp/enroll", &token, None)
        .await;
    let key = started.body["manual_key"].as_str().unwrap().to_owned();
    let secret = common::totp::secret_of(&key);
    let ok = app
        .bearer(
            "POST",
            "/auth/mfa/totp/confirm",
            &token,
            Some(json!({"code": code(&secret, app.clock.now())})),
        )
        .await;
    let user_id = res.body["user"]["id"].as_str().unwrap();
    let row = app
        .db
        .table::<TotpRow>()
        .get(&totp_key(user_id))
        .await
        .unwrap()
        .unwrap();
    let stored = serde_json::to_string(&row).unwrap();
    assert!(!stored.contains(&key));
    for c in ok.body["recovery_codes"].as_array().unwrap() {
        let c = c.as_str().unwrap().replace('-', "");
        assert!(!stored.contains(&c));
    }
    assert!(row.enabled);
    assert_eq!(row.recovery_codes.len(), 10);
}

#[tokio::test]
async fn settings_routes_need_an_access_token() {
    let app = app();
    for (method, path) in [
        ("GET", "/auth/mfa/totp"),
        ("POST", "/auth/mfa/totp/enroll"),
        ("POST", "/auth/mfa/totp/confirm"),
        ("POST", "/auth/mfa/totp/disable"),
        ("POST", "/auth/mfa/recovery-codes"),
    ] {
        let res = app
            .bearer(method, path, "not-a-token", Some(json!({"code": "123456"})))
            .await;
        assert_eq!(res.status, 401, "{path}");
        assert_eq!(res.body["code"], "unauthorized");
    }
}

#[tokio::test]
async fn an_enrollment_must_be_confirmed_within_15_minutes() {
    let app = app();
    let (res, _) = app.sign_in(ANN).await;
    let token = token(&res);
    let started = app
        .bearer("POST", "/auth/mfa/totp/enroll", &token, None)
        .await;
    let secret = common::totp::secret_of(started.body["manual_key"].as_str().unwrap());
    app.clock.advance(15 * 60);
    // The access token expired meanwhile: the app refreshes first.
    let (res, _) = app.sign_in(ANN).await;
    let res = app
        .bearer(
            "POST",
            "/auth/mfa/totp/confirm",
            &token_of(&res),
            Some(json!({"code": code(&secret, app.clock.now())})),
        )
        .await;
    assert_eq!(res.status, 409);
    assert_eq!(res.body, json!({"code": "mfa_enrollment_expired"}));
}

fn token_of(res: &common::Res) -> String {
    token(res)
}

#[tokio::test]
async fn confirming_upgrades_this_session_and_ends_the_others() {
    let app = app();
    let (_, other_device) = app.sign_in(ANN).await;
    let (_, _, cookie) = app.enroll_totp(ANN).await;

    // This session refreshes into a two-factor token.
    let res = app.with_cookie("/auth/refresh", &cookie).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    let user = app.verify_access_token(&token(&res)).await.unwrap();
    assert_eq!(user.amr, vec!["email".to_owned(), "otp".to_owned()]);
    assert!(user.has_mfa() && user.mfa_enrolled);
    assert!(user.session_id.is_some());

    // A session started before TOTP was turned on is over.
    let res = app.with_cookie("/auth/refresh", &other_device).await;
    assert_eq!(res.status, 401);
}

#[tokio::test]
async fn sign_in_with_totp_needs_step_2_before_any_session() {
    let app = app();
    let (secret, _) = enrolled(&app).await;

    assert_eq!(app.request_code(ANN).await.status, 202);
    let res = app.verify(ANN, &app.last_code(ANN)).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, json!({"mfa_required": true, "expires_in": 300}));
    assert!(res.refresh_cookie().is_none());
    let cookie = res.cookie_header("saas_template_mfa").unwrap();
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Path=/auth/mfa",
        "Max-Age=300",
    ] {
        assert!(cookie.contains(attr), "{cookie} lacks {attr}");
    }
    let challenge = res.cookie("saas_template_mfa").unwrap();

    let wrong = app.mfa_verify(&challenge, "000000").await;
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.body, json!({"code": "invalid_code"}));

    let ok = app
        .mfa_verify(&challenge, &code(&secret, app.clock.now()))
        .await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
    assert_eq!(ok.body["user"]["email"], ANN);
    assert!(ok.refresh_cookie().is_some_and(|c| !c.is_empty()));
    assert_eq!(
        ok.cookie("saas_template_mfa").as_deref(),
        Some(""),
        "challenge cleared"
    );
    let user = app.verify_access_token(&token(&ok)).await.unwrap();
    assert_eq!(user.amr, vec!["email".to_owned(), "otp".to_owned()]);

    // Refresh keeps the two-factor level.
    app.clock.advance(60);
    let refreshed = app
        .with_cookie("/auth/refresh", &ok.refresh_cookie().unwrap())
        .await;
    let user = app.verify_access_token(&token(&refreshed)).await.unwrap();
    assert!(user.has_mfa());
    // So does a grace refresh (another tab presenting the rotated cookie).
    let graced = app
        .with_cookie("/auth/refresh", &ok.refresh_cookie().unwrap())
        .await;
    assert_eq!(graced.status, 200, "{:?}", graced.body);
    assert!(graced.refresh_cookie().is_none(), "access token only");
    let user = app.verify_access_token(&token(&graced)).await.unwrap();
    assert_eq!(user.amr, vec!["email".to_owned(), "otp".to_owned()]);

    // The challenge is single use.
    app.clock.advance(30);
    let again = app
        .mfa_verify(&challenge, &code(&secret, app.clock.now()))
        .await;
    assert_eq!(again.status, 401);
    assert_eq!(again.body, json!({"code": "mfa_expired"}));
}

#[tokio::test]
async fn a_totp_code_is_accepted_once() {
    let app = app();
    let (secret, _) = enrolled(&app).await;
    let now_code = code(&secret, app.clock.now());
    let challenge = app.first_factor(ANN).await;
    assert_eq!(app.mfa_verify(&challenge, &now_code).await.status, 200);

    // Same code again on a new sign-in: refused (replay).
    let challenge = app.first_factor(ANN).await;
    let res = app.mfa_verify(&challenge, &now_code).await;
    assert_eq!(res.status, 401);
    // An older step (still inside the window) is refused too.
    let old = code(&secret, app.clock.now() - 30);
    assert_eq!(app.mfa_verify(&challenge, &old).await.status, 401);

    // The next step's code works.
    app.clock.advance(30);
    let res = app
        .mfa_verify(&challenge, &code(&secret, app.clock.now()))
        .await;
    assert_eq!(res.status, 200, "{:?}", res.body);
}

#[tokio::test]
async fn one_step_of_clock_skew_is_accepted_two_are_not() {
    let app = app();
    let (secret, _) = enrolled(&app).await;
    app.clock.advance(120);
    let challenge = app.first_factor(ANN).await;
    let two_back = code(&secret, app.clock.now() - 60);
    assert_eq!(app.mfa_verify(&challenge, &two_back).await.status, 401);
    let one_back = code(&secret, app.clock.now() - 30);
    assert_eq!(app.mfa_verify(&challenge, &one_back).await.status, 200);

    app.clock.advance(120);
    let challenge = app.first_factor(ANN).await;
    let ahead = code(&secret, app.clock.now() + 30);
    assert_eq!(app.mfa_verify(&challenge, &ahead).await.status, 200);
}

#[tokio::test]
async fn a_recovery_code_signs_in_once() {
    let app = app();
    let (_, codes) = enrolled(&app).await;
    let challenge = app.first_factor(ANN).await;
    // Typed in upper case without the dash: still accepted.
    let typed = codes[3].replace('-', "").to_uppercase();
    let res = app.mfa_verify(&challenge, &typed).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    let user = app.verify_access_token(&token(&res)).await.unwrap();
    assert!(user.has_mfa());
    assert_eq!(status(&app, &token(&res)).await["recovery_codes_left"], 9);

    let challenge = app.first_factor(ANN).await;
    assert_eq!(app.mfa_verify(&challenge, &codes[3]).await.status, 401);
    assert_eq!(app.mfa_verify(&challenge, &codes[4]).await.status, 200);
}

#[tokio::test]
async fn five_wrong_entries_burn_the_challenge() {
    let app = app();
    let (secret, _) = enrolled(&app).await;
    let challenge = app.first_factor(ANN).await;
    for i in 1..=4 {
        let res = app.mfa_verify(&challenge, "000000").await;
        assert_eq!(res.status, 401, "entry {i}");
    }
    let res = app.mfa_verify(&challenge, "000000").await;
    assert_eq!(res.status, 429);
    assert_eq!(res.body, json!({"code": "too_many_attempts"}));
    let res = app
        .mfa_verify(&challenge, &code(&secret, app.clock.now()))
        .await;
    assert_eq!(res.status, 429, "even the right code");
}

#[tokio::test]
async fn the_challenge_expires_after_5_minutes() {
    let app = app();
    let (secret, _) = enrolled(&app).await;
    let challenge = app.first_factor(ANN).await;
    app.clock.advance(5 * 60);
    let res = app
        .mfa_verify(&challenge, &code(&secret, app.clock.now()))
        .await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "mfa_expired"}));
    // Without any challenge cookie.
    let res = app
        .post("/auth/mfa/verify", json!({"code": "123456"}))
        .await;
    assert_eq!(res.body, json!({"code": "mfa_expired"}));
}

#[tokio::test]
async fn code_guesses_are_rate_limited_per_user_across_challenges() {
    let app = app();
    let (secret, _) = enrolled(&app).await;
    // Start of a fresh 10-minute window (the enrollment confirm counted too).
    let now = app.clock.now();
    app.clock.set(now - now.rem_euclid(600) + 600);
    // 4 wrong entries per challenge (below its own limit of 5), new
    // challenges after that: the per-user limit still stops at 10.
    let mut checks = 0;
    let mut limited = None;
    'outer: for _ in 0..3 {
        let challenge = app.first_factor(ANN).await;
        for _ in 0..4 {
            let res = app.mfa_verify(&challenge, "000000").await;
            if res.status == 429 {
                limited = Some(res);
                break 'outer;
            }
            checks += 1;
        }
    }
    let res = limited.expect("rate limited");
    assert_eq!(checks, 10, "10 checks per 10 minutes");
    assert_eq!(res.body, json!({"code": "rate_limited"}));
    assert!(res.retry_after.is_some());
    app.clock.advance(600);
    sign_in_with_totp(&app, &secret).await;
}

#[tokio::test]
async fn regenerating_recovery_codes_needs_a_fresh_code_and_replaces_them() {
    let app = app();
    let (secret, old) = enrolled(&app).await;
    let res = sign_in_with_totp(&app, &secret).await;
    let token = token(&res);
    let refused = app
        .bearer(
            "POST",
            "/auth/mfa/recovery-codes",
            &token,
            Some(json!({"code": "000000"})),
        )
        .await;
    assert_eq!(refused.status, 422);

    app.clock.advance(30);
    let res = app
        .bearer(
            "POST",
            "/auth/mfa/recovery-codes",
            &token,
            Some(json!({"code": code(&secret, app.clock.now())})),
        )
        .await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    let new: Vec<String> = res.body["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(new.len(), 10);
    assert!(new.iter().all(|c| !old.contains(c)));

    let challenge = app.first_factor(ANN).await;
    assert_eq!(app.mfa_verify(&challenge, &old[0]).await.status, 401);
    assert_eq!(app.mfa_verify(&challenge, &new[0]).await.status, 200);
}

#[tokio::test]
async fn disabling_needs_a_fresh_code_then_sign_in_is_one_step_again() {
    let app = app();
    let (secret, codes) = enrolled(&app).await;
    let res = sign_in_with_totp(&app, &secret).await;
    let token = token(&res);
    let cookie = res.refresh_cookie().unwrap();
    let refused = app
        .bearer(
            "POST",
            "/auth/mfa/totp/disable",
            &token,
            Some(json!({"code": "abcde-fghjk"})),
        )
        .await;
    assert_eq!(refused.status, 422);

    let res = app
        .bearer(
            "POST",
            "/auth/mfa/totp/disable",
            &token,
            Some(json!({"code": codes[0]})),
        )
        .await;
    assert_eq!(res.status, 204, "{:?}", res.body);
    assert_eq!(status(&app, &token).await["enabled"], false);

    // The running session loses `otp` at its next refresh.
    let res = app.with_cookie("/auth/refresh", &cookie).await;
    let user = app.verify_access_token(&token_of(&res)).await.unwrap();
    assert!(!user.has_mfa() && !user.mfa_enrolled);

    let (res, _) = app.sign_in(ANN).await;
    assert!(res.body["access_token"].is_string());
    let again = app
        .bearer(
            "POST",
            "/auth/mfa/totp/disable",
            &token_of(&res),
            Some(json!({"code": "123456"})),
        )
        .await;
    assert_eq!(again.body, json!({"code": "mfa_not_enabled"}));
}

#[tokio::test]
async fn google_sign_in_with_totp_returns_with_a_step_2_challenge() {
    let fake = FakeOidc::start().await;
    let app = app_with(vec![fake.provider()]);
    let (secret, _) = enrolled(&app).await;

    let return_to = "http://localhost:5173/users?q=x";
    let res = app
        .google_sign_in(&fake, return_to, |nonce| {
            fake.claims(nonce, "google-sub-ann", ANN)
        })
        .await;
    assert_eq!(res.status, 302, "{:?}", res.body);
    assert_eq!(
        res.location.as_deref(),
        Some("http://localhost:5173/users?q=x&auth_mfa=required")
    );
    assert!(
        res.cookie("saas_template_refresh").is_none(),
        "no session yet"
    );
    let challenge = res.cookie("saas_template_mfa").unwrap();

    let ok = app
        .mfa_verify(&challenge, &code(&secret, app.clock.now()))
        .await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
    let user = app.verify_access_token(&token(&ok)).await.unwrap();
    assert_eq!(user.amr, vec!["google".to_owned(), "otp".to_owned()]);
}

#[tokio::test]
async fn without_totp_the_token_says_which_first_factor_was_used() {
    let app = app();
    let (res, _) = app.sign_in(ANN).await;
    let user = app.verify_access_token(&token(&res)).await.unwrap();
    assert_eq!(user.amr, vec!["email".to_owned()]);
    assert!(!user.has_mfa() && !user.mfa_enrolled);
}
