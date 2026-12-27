//! Seam 1: Rate Card admin routes and the deploy-time seed of the repo
//! versions, through the `spend` router.

mod common;

use axum::http::StatusCode;
use common::{ADMIN, ADMIN_EMAIL, ADMIN_ID, ADMIN_NOT_VERIFIED, CUSTOMER, T0, app, json};
use infra_audit::{AuditLog, AuditQuery};
use serde_json::json;
use spend::domain::entities::rate_card::RateCardBook;
use spend::domain::usecases::price_message::{MessageToPrice, Price, price_message};

const LIST: &str = "/spend/admin/rate-cards";

const CSV: &str = "market,countries,currency,marketing,utility,authentication,authentication_international\n\
Brazil,BR,USD,0.07,0.008,0.008,\n\
Other,*,USD,0.06,0.0077,,\n";

fn upload(effective_from: &str) -> serde_json::Value {
    json!({ "effective_from": effective_from, "csv": CSV, "reason": "Meta card of January" })
}

#[tokio::test]
async fn every_route_needs_a_two_step_verified_admin() {
    let t = app();
    for token in [None, Some(CUSTOMER), Some(ADMIN_NOT_VERIFIED)] {
        let expected = match token {
            None => StatusCode::UNAUTHORIZED,
            _ => StatusCode::FORBIDDEN,
        };
        assert_eq!(t.get(token, LIST).await.status, expected);
        assert_eq!(t.get(token, &format!("{LIST}/x")).await.status, expected);
        assert_eq!(
            t.post(token, LIST, &upload("2027-01-01")).await.status,
            expected
        );
    }
    assert_eq!(t.get(Some(ADMIN), LIST).await.status, StatusCode::OK);
}

#[tokio::test]
async fn the_seed_loads_the_repo_versions_once() {
    let t = app();
    assert_eq!(json(&t.get(Some(ADMIN), LIST).await)["items"], json!([]));

    assert_eq!(spend::seed_rate_cards(&t.infra).await.unwrap(), 1);
    // A second cold start (or deploy) adds nothing.
    assert_eq!(spend::seed_rate_cards(&t.infra).await.unwrap(), 0);

    let list = json(&t.get(Some(ADMIN), LIST).await);
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let v = &items[0];
    assert_eq!(v["effective_from"], "2026-10-01");
    assert_eq!(v["source"], "repo");
    assert_eq!(v["status"], "active");
    assert_eq!(v["uploaded_by"], json!(null));
    assert!(v["markets"].as_u64().unwrap() >= 40);
    assert!(v["countries"].as_u64().unwrap() > 100);
    assert_eq!(v["currencies"], json!(["USD"]));
}

#[tokio::test]
async fn an_upload_becomes_a_scheduled_version_and_is_audited() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();

    let r = t.post(Some(ADMIN), LIST, &upload("2027-01-01")).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let created = json(&r);
    assert_eq!(created["effective_from"], "2027-01-01");
    assert_eq!(created["source"], "upload");
    assert_eq!(created["status"], "scheduled");
    assert_eq!(created["markets"], 2);
    assert_eq!(created["reason"], "Meta card of January");
    assert_eq!(created["uploaded_at"], T0);
    assert_eq!(
        created["uploaded_by"],
        json!({ "id": ADMIN_ID, "email": ADMIN_EMAIL })
    );
    let id = created["id"].as_str().unwrap().to_owned();

    let list = json(&t.get(Some(ADMIN), LIST).await);
    let statuses: Vec<(&str, &str)> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["effective_from"].as_str().unwrap(),
                v["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        statuses,
        vec![("2027-01-01", "scheduled"), ("2026-10-01", "active")]
    );

    let audit = AuditLog::new(t.db.clone())
        .list(&AuditQuery::all(10))
        .await
        .unwrap();
    assert_eq!(audit.items.len(), 1);
    let entry = &audit.items[0];
    assert_eq!(entry.action, "spend.rate_card.uploaded");
    assert_eq!(entry.actor.email, ADMIN_EMAIL);
    assert_eq!(entry.after["id"], id.as_str());
    assert_eq!(entry.after["effective_from"], "2027-01-01");
    assert_eq!(entry.reason.as_deref(), Some("Meta card of January"));

    // Once its date comes, it is the active version.
    t.clock.set(1_798_761_600);
    let list = json(&t.get(Some(ADMIN), LIST).await);
    assert_eq!(list["items"][0]["status"], "active");
    assert_eq!(list["items"][1]["status"], "past");
}

#[tokio::test]
async fn the_detail_lists_markets_countries_and_rates() {
    let t = app();
    let created = json(&t.post(Some(ADMIN), LIST, &upload("2027-01-01")).await);
    let id = created["id"].as_str().unwrap();

    let r = t.get(Some(ADMIN), &format!("{LIST}/{id}")).await;
    assert_eq!(r.status, StatusCode::OK);
    let d = json(&r);
    assert_eq!(d["id"], id);
    assert_eq!(
        d["rates"],
        json!([
            { "market": "Brazil", "countries": ["BR"], "every_other_country": false, "currency": "USD",
              "marketing": "0.07", "utility": "0.008", "authentication": "0.008", "authentication_international": null },
            { "market": "Other", "countries": [], "every_other_country": true, "currency": "USD",
              "marketing": "0.06", "utility": "0.0077", "authentication": null, "authentication_international": null },
        ])
    );

    let missing = t.get(Some(ADMIN), &format!("{LIST}/nope")).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(json(&missing)["code"], "not_found");
}

#[tokio::test]
async fn a_same_date_upload_supersedes_and_prices_from_then_on() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let r = t.post(Some(ADMIN), LIST, &upload("2026-10-01")).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(json(&r)["status"], "active");

    let list = json(&t.get(Some(ADMIN), LIST).await);
    let items = list["items"].as_array().unwrap();
    assert_eq!(
        (items[0]["source"].as_str(), items[0]["status"].as_str()),
        (Some("upload"), Some("active"))
    );
    assert_eq!(
        (items[1]["source"].as_str(), items[1]["status"].as_str()),
        (Some("repo"), Some("superseded"))
    );

    // The pricing engine over the stored versions uses the upload.
    let book: RateCardBook = spend::load_rate_cards(&t.infra).await.unwrap();
    let price = price_message(
        &book,
        &MessageToPrice {
            at: T0,
            recipient_country: Some("BR"),
            category: Some("marketing"),
            service_sent_before: 0,
        },
    );
    match price {
        Price::Priced(p) => assert_eq!(p.amount.micros, 70_000),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_bad_upload_is_refused_whole_with_the_reason() {
    let t = app();
    let bad_csv = "market,countries,currency,marketing,utility,authentication,authentication_international\n\
Brazil,BR,USD,0.07,,,\n\
Chile,CL,USD,abc,,,\n";
    let r = t
        .post(
            Some(ADMIN),
            LIST,
            &json!({ "effective_from": "2027-01-01", "csv": bad_csv }),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json(&r),
        json!({ "code": "invalid_rate_card", "line": 3, "problem": "rate" })
    );

    for date in ["2027-13-01", "", "tomorrow"] {
        let r = t
            .post(
                Some(ADMIN),
                LIST,
                &json!({ "effective_from": date, "csv": CSV }),
            )
            .await;
        assert_eq!(json(&r)["code"], "invalid_effective_date", "{date}");
    }

    let long = "x".repeat(501);
    let r = t
        .post(
            Some(ADMIN),
            LIST,
            &json!({ "effective_from": "2027-01-01", "csv": CSV, "reason": long }),
        )
        .await;
    assert_eq!(json(&r)["code"], "reason_too_long");

    let r = t.post(Some(ADMIN), LIST, &json!({ "csv": CSV })).await;
    assert_eq!(
        (r.status, json(&r)["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_body"))
    );

    // Nothing was stored or audited.
    assert_eq!(json(&t.get(Some(ADMIN), LIST).await)["items"], json!([]));
    let audit = AuditLog::new(t.db.clone())
        .list(&AuditQuery::all(10))
        .await
        .unwrap();
    assert!(audit.items.is_empty());
}

#[tokio::test]
async fn two_uploads_in_the_same_second_for_one_date_conflict() {
    let t = app();
    assert_eq!(
        t.post(Some(ADMIN), LIST, &upload("2027-01-01"))
            .await
            .status,
        StatusCode::CREATED
    );
    let r = t.post(Some(ADMIN), LIST, &upload("2027-01-01")).await;
    assert_eq!(
        (r.status, json(&r)["code"].as_str()),
        (StatusCode::CONFLICT, Some("version_exists"))
    );
}
