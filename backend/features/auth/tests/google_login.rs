//! Seam 1: Google sign-in (OIDC authorization code + PKCE, state, nonce)
//! against a fake OIDC provider (wiremock, RS256 test key).

mod common;

use auth::data::datasources::db_datasource::{LoginIdentityRow, UserRow, identity_key, user_key};
use common::oidc::{CLIENT_ID, FakeOidc, encode};
use common::{PUBLIC_URL, TestApp, app_with};

const RETURN_TO: &str = "http://localhost:3000/en/sign-in";

async fn google() -> (TestApp, FakeOidc) {
    let fake = FakeOidc::start().await;
    (app_with(vec![fake.provider()]), fake)
}

async fn identity(app: &TestApp, method: &str, subject: &str) -> Option<LoginIdentityRow> {
    app.db
        .table::<LoginIdentityRow>()
        .get(&identity_key(method, subject))
        .await
        .unwrap()
}

/// The session the browser holds after the redirect (the app restores it
/// with `/auth/refresh` on load).
async fn session_email(app: &TestApp, res: &common::Res) -> Option<String> {
    let cookie = res.refresh_cookie().filter(|c| !c.is_empty())?;
    let r = app.with_cookie("/auth/refresh", &cookie).await;
    (r.status == 200).then(|| r.body["user"]["email"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn google_sign_in_creates_the_user_and_returns_to_the_app_signed_in() {
    let (app, fake) = google().await;

    let started = app.google_started(RETURN_TO).await;
    let location = started.res.location.clone().unwrap();
    assert!(location.starts_with(&format!("{}/authorize?", fake.issuer())));
    let p = &started.params;
    assert_eq!(p["response_type"], "code");
    assert_eq!(p["client_id"], CLIENT_ID);
    assert_eq!(
        p["redirect_uri"],
        format!("{PUBLIC_URL}/auth/oidc/google/callback")
    );
    assert!(p["scope"].split(' ').any(|s| s == "openid"));
    assert!(p["scope"].split(' ').any(|s| s == "email"));
    assert_eq!(p["code_challenge_method"], "S256");
    assert!(p["code_challenge"].len() >= 43);
    assert!(started.state.len() >= 22 && started.nonce.len() >= 22);
    // The state is bound to this browser by a short-lived cookie.
    let cookie = started.res.cookie_header("saas_template_oidc").unwrap();
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/auth/oidc",
        "Max-Age=600",
    ] {
        assert!(cookie.contains(attr), "{cookie} lacks {attr}");
    }

    fake.will_issue(
        "good-code",
        &fake.claims(&started.nonce, "google-sub-1", "Bea@Example.com"),
    )
    .await;
    let res = app
        .google_callback(
            &format!("code=good-code&state={}", encode(&started.state)),
            Some(&started.cookie),
        )
        .await;
    assert_eq!(res.status, 302, "{:?}", res.body);
    assert_eq!(res.location.as_deref(), Some(RETURN_TO));
    let refresh = res.cookie_header("saas_template_refresh").unwrap();
    assert!(refresh.contains("HttpOnly") && refresh.contains("Path=/auth"));
    assert_eq!(
        res.cookie("saas_template_oidc").as_deref(),
        Some(""),
        "state cookie cleared"
    );
    assert_eq!(fake.hits("/token").await, 1);

    assert_eq!(
        session_email(&app, &res).await.as_deref(),
        Some("bea@example.com")
    );
    // User + Google Login Identity + email Login Identity (the address is
    // verified, so a later email-code sign-in finds the same user).
    let google = identity(&app, "google", "google-sub-1").await.unwrap();
    let email = identity(&app, "email", "bea@example.com").await.unwrap();
    assert_eq!(google.user_id, email.user_id);
    let user = app
        .db
        .table::<UserRow>()
        .get(&user_key(&google.user_id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.email, "bea@example.com");
}

/// Location must be `back` with `auth_error=<code>`, no session.
fn assert_failed(res: &common::Res, back: &str, code: &str) {
    assert_eq!(res.status, 302, "{:?}", res.body);
    assert_eq!(
        res.location.as_deref(),
        Some(format!("{back}?auth_error={code}").as_str())
    );
    assert!(res.refresh_cookie().is_none(), "no session cookie");
}

#[tokio::test]
async fn a_callback_with_a_wrong_or_missing_state_is_refused() {
    let (app, fake) = google().await;
    let started = app.google_started(RETURN_TO).await;
    fake.will_issue(
        "good-code",
        &fake.claims(&started.nonce, "s1", "a@example.com"),
    )
    .await;

    // Unknown state: we don't know where to go back, so the app's root.
    let res = app
        .google_callback("code=good-code&state=forged", Some(&started.cookie))
        .await;
    assert_failed(&res, "http://localhost:3000/", "oidc_failed");
    let res = app.google_callback("code=good-code", None).await;
    assert_failed(&res, "http://localhost:3000/", "oidc_failed");
    assert_eq!(fake.hits("/token").await, 0, "no code exchange");
}

#[tokio::test]
async fn a_callback_from_another_browser_is_refused() {
    // Login CSRF: an attacker's state + code sent to a victim's browser,
    // which has another (or no) state cookie.
    let (app, fake) = google().await;
    let attacker = app.google_started(RETURN_TO).await;
    let victim = app.google_started(RETURN_TO).await;
    fake.will_issue(
        "good-code",
        &fake.claims(&attacker.nonce, "s1", "a@example.com"),
    )
    .await;
    let query = format!("code=good-code&state={}", encode(&attacker.state));
    assert_failed(
        &app.google_callback(&query, Some(&victim.cookie)).await,
        RETURN_TO,
        "oidc_failed",
    );
    assert_eq!(fake.hits("/token").await, 0);
}

#[tokio::test]
async fn a_state_works_once_and_for_ten_minutes() {
    let (app, fake) = google().await;
    let started = app.google_started(RETURN_TO).await;
    let query = format!("code=good-code&state={}", encode(&started.state));
    fake.will_issue(
        "good-code",
        &fake.claims(&started.nonce, "s1", "a@example.com"),
    )
    .await;
    let res = app.google_callback(&query, Some(&started.cookie)).await;
    assert_eq!(res.location.as_deref(), Some(RETURN_TO));
    // Replay of the same callback.
    assert_failed(
        &app.google_callback(&query, Some(&started.cookie)).await,
        "http://localhost:3000/",
        "oidc_failed",
    );

    // Too late.
    let started = app.google_started(RETURN_TO).await;
    app.clock.advance(601);
    let query = format!("code=good-code&state={}", encode(&started.state));
    assert_failed(
        &app.google_callback(&query, Some(&started.cookie)).await,
        "http://localhost:3000/",
        "oidc_failed",
    );
}

#[tokio::test]
async fn an_id_token_with_a_wrong_nonce_is_refused() {
    let (app, fake) = google().await;
    let res = app
        .google_sign_in(&fake, RETURN_TO, |_| {
            fake.claims("someone-elses-nonce", "s1", "a@example.com")
        })
        .await;
    assert_failed(&res, RETURN_TO, "oidc_failed");
    assert!(identity(&app, "google", "s1").await.is_none());
}

#[tokio::test]
async fn an_id_token_for_another_client_is_refused() {
    let (app, fake) = google().await;
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            let mut c = fake.claims(n, "s1", "a@example.com");
            c["aud"] = "another-client.apps.example.test".into();
            c
        })
        .await;
    assert_failed(&res, RETURN_TO, "oidc_failed");
}

#[tokio::test]
async fn an_id_token_from_another_issuer_is_refused() {
    let (app, fake) = google().await;
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            let mut c = fake.claims(n, "s1", "a@example.com");
            c["iss"] = "https://evil.example".into();
            c
        })
        .await;
    assert_failed(&res, RETURN_TO, "oidc_failed");
}

#[tokio::test]
async fn an_expired_id_token_is_refused() {
    let (app, fake) = google().await;
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            let mut c = fake.claims(n, "s1", "a@example.com");
            c["iat"] = (common::T0 - 7200).into();
            c["exp"] = (common::T0 - 3600).into();
            c
        })
        .await;
    assert_failed(&res, RETURN_TO, "oidc_failed");
}

#[tokio::test]
async fn an_id_token_with_a_bad_signature_is_refused() {
    let (app, fake) = google().await;
    let started = app.google_started(RETURN_TO).await;
    let good = fake.sign(&fake.claims(&started.nonce, "s1", "a@example.com"));
    // Header and claims of one token, signature of another.
    let other = fake.sign(&fake.claims(&started.nonce, "s2", "b@example.com"));
    let forged = format!(
        "{}.{}",
        good.rsplit_once('.').unwrap().0,
        other.rsplit_once('.').unwrap().1
    );
    wiremock::Mock::given(wiremock::matchers::path("/token"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "x", "token_type": "Bearer", "id_token": forged,
            })),
        )
        .mount(&fake.server)
        .await;
    let res = app
        .google_callback(
            &format!("code=c&state={}", encode(&started.state)),
            Some(&started.cookie),
        )
        .await;
    assert_failed(&res, RETURN_TO, "oidc_failed");
}

#[tokio::test]
async fn an_unverified_google_email_is_refused() {
    let (app, fake) = google().await;
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            let mut c = fake.claims(n, "s1", "a@example.com");
            c["email_verified"] = false.into();
            c
        })
        .await;
    assert_failed(&res, RETURN_TO, "oidc_unverified_email");
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            let mut c = fake.claims(n, "s1", "a@example.com");
            c.as_object_mut().unwrap().remove("email_verified");
            c
        })
        .await;
    assert_failed(&res, RETURN_TO, "oidc_unverified_email");
    assert!(identity(&app, "google", "s1").await.is_none());
}

#[tokio::test]
async fn a_disposable_google_email_is_refused() {
    let (app, fake) = google().await;
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            fake.claims(n, "s1", "temp@mailinator.com")
        })
        .await;
    assert_failed(&res, RETURN_TO, "disposable_email");
}

#[tokio::test]
async fn cancelling_at_google_returns_with_a_cancelled_error() {
    let (app, fake) = google().await;
    let started = app.google_started(RETURN_TO).await;
    let res = app
        .google_callback(
            &format!("error=access_denied&state={}", encode(&started.state)),
            Some(&started.cookie),
        )
        .await;
    assert_failed(&res, RETURN_TO, "oidc_cancelled");
    assert_eq!(fake.hits("/token").await, 0);
}

#[tokio::test]
async fn google_links_to_the_user_with_the_same_email() {
    let (app, fake) = google().await;
    let (signed_up, _) = app.sign_in("cara@example.com").await;
    let user_id = signed_up.body["user"]["id"].as_str().unwrap().to_owned();

    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            fake.claims(n, "google-cara", "Cara@Example.com")
        })
        .await;
    assert_eq!(res.location.as_deref(), Some(RETURN_TO));
    let session = app
        .with_cookie("/auth/refresh", &res.refresh_cookie().unwrap())
        .await;
    assert_eq!(session.body["user"]["id"], user_id.as_str());
    assert_eq!(
        identity(&app, "google", "google-cara")
            .await
            .unwrap()
            .user_id,
        user_id
    );

    // Next time Google finds the user by its Login Identity, even when the
    // Google account's email changed meanwhile.
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            fake.claims(n, "google-cara", "cara.new@example.com")
        })
        .await;
    let session = app
        .with_cookie("/auth/refresh", &res.refresh_cookie().unwrap())
        .await;
    assert_eq!(session.body["user"]["id"], user_id.as_str());
    assert_eq!(session.body["user"]["email"], "cara@example.com");

    // A user created by Google can also sign in by email code.
    let res = app
        .google_sign_in(&fake, RETURN_TO, |n| {
            fake.claims(n, "google-dan", "dan@example.com")
        })
        .await;
    let google_user = app
        .with_cookie("/auth/refresh", &res.refresh_cookie().unwrap())
        .await
        .body["user"]["id"]
        .clone();
    let (by_code, _) = app.sign_in("dan@example.com").await;
    assert_eq!(by_code.body["user"]["id"], google_user);
    assert_eq!(by_code.body["new_user"], false);
}

#[tokio::test]
async fn discovery_and_keys_are_fetched_once() {
    let (app, fake) = google().await;
    for sub in ["s1", "s2", "s3"] {
        let res = app
            .google_sign_in(&fake, RETURN_TO, |n| {
                fake.claims(n, sub, &format!("{sub}@example.com"))
            })
            .await;
        assert_eq!(res.location.as_deref(), Some(RETURN_TO));
    }
    assert_eq!(fake.hits("/.well-known/openid-configuration").await, 1);
    assert_eq!(fake.hits("/jwks").await, 1);
}

#[tokio::test]
async fn return_urls_outside_the_app_and_admin_are_refused() {
    let (app, fake) = google().await;
    for evil in [
        "https://evil.example/",
        "http://localhost:3000.evil.example/",
        "http://localhost:3000@evil.example/",
        "http://localhost:30000/",
        "https://localhost:3000/",
        "//evil.example/",
        "/en/sign-in",
        "http://localhost:3000//evil.example/",
        "http://localhost:3000/\\evil.example",
        "javascript:alert(1)",
        "",
    ] {
        let res = app.google_start(evil).await;
        assert_eq!(res.status, 400, "{evil}");
        assert_eq!(res.body["code"], "invalid_return_url", "{evil}");
        assert!(res.location.is_none());
    }
    let res = app.get("/auth/oidc/google/start", None).await;
    assert_eq!(res.status, 400);
    assert_eq!(fake.hits("/.well-known/openid-configuration").await, 0);

    // App and admin origins are fine, with any path, query or fragment.
    for ok in [
        "http://localhost:3000",
        "http://localhost:5173/?next=%2Fusers",
        "http://localhost:3000/vi/sign-in#top",
    ] {
        assert_eq!(app.google_start(ok).await.status, 302, "{ok}");
    }
}

#[tokio::test]
async fn errors_keep_the_return_url_query_and_fragment() {
    let (app, _fake) = google().await;
    let back = "http://localhost:5173/?next=users#x";
    let started = app.google_started(back).await;
    let res = app
        .google_callback(
            &format!("error=access_denied&state={}", encode(&started.state)),
            Some(&started.cookie),
        )
        .await;
    assert_eq!(
        res.location.as_deref(),
        Some("http://localhost:5173/?next=users&auth_error=oidc_cancelled#x")
    );
}

#[tokio::test]
async fn unknown_providers_are_not_found() {
    let (app, _fake) = google().await;
    let res = app
        .get(
            &format!("/auth/oidc/okta/start?return_to={}", encode(RETURN_TO)),
            None,
        )
        .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body["code"], "unknown_provider");
    // Without providers configured, Google is unknown too.
    let res = common::app().google_start(RETURN_TO).await;
    assert_eq!(res.status, 404);
}

#[tokio::test]
async fn a_provider_that_is_down_sends_the_user_back_with_an_error() {
    let fake = FakeOidc::start().await;
    let mut provider = fake.provider();
    provider.issuer = "http://127.0.0.1:9".to_owned();
    let app = app_with(vec![provider]);
    let res = app.google_start(RETURN_TO).await;
    assert_failed(&res, RETURN_TO, "oidc_failed");
}
