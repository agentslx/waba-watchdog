//! Seam 1: the countries of the monitored Phone Numbers go to `billing`
//! (`regional_band.countries`, Regional Band input) after every change of
//! the monitored numbers: connect and remove. Only country codes leave
//! `ingest`, never the numbers.

mod common;

use common::connections::{ANN, ConnectionsApp, META_TOKEN, T0};
use infra_meta_graph::fake::{FakeToken, FakeWaba};
use shared_entities::regional_band::{BandCountries, event_types};

const WABA_IN: &str = "1009";
const TOKEN_IN: &str = "EAAFakeSystemUserTokenAnn0009indi";

fn reported(app: &ConnectionsApp) -> Vec<BandCountries> {
    app.bus
        .published_of(event_types::BAND_COUNTRIES)
        .into_iter()
        .map(|e| e.decode().unwrap())
        .collect()
}

fn with_indian_and_brazilian_numbers(app: &ConnectionsApp) {
    app.meta.add_waba(
        FakeWaba::new(WABA_IN, "Acme India", "INR")
            .phone("2091", "+91 98765 43210", "Acme IN", "GREEN")
            .phone("2092", "+55 11 98765-4321", "Acme BR", "GREEN")
            .phone("2093", "+91 98765 43211", "Acme IN 2", "GREEN"),
    );
    app.meta
        .add_token(TOKEN_IN, FakeToken::read_only(&[WABA_IN]));
}

#[tokio::test]
async fn connecting_reports_the_countries_of_the_new_numbers() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    with_indian_and_brazilian_numbers(&app);

    let res = app.connect(ANN, TOKEN_IN).await;
    assert_eq!(res.status, 201, "{}", res.raw);

    let events = app.bus.published_of(event_types::BAND_COUNTRIES);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].workspace_id.as_deref(), Some(ws.as_str()));
    let body = serde_json::to_string(&events[0]).unwrap();
    assert!(!body.contains("98765"), "no phone number leaves ingest");
    assert_eq!(
        reported(&app),
        vec![BandCountries {
            workspace_id: ws,
            countries: vec!["BR".to_owned(), "IN".to_owned()],
            unknown_numbers: 0,
            phone_numbers: 3,
            as_of: T0,
        }]
    );
}

#[tokio::test]
async fn numbers_without_a_certain_country_are_counted_as_unknown() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    // The default fake WABA has two fictional +1 555 numbers.
    app.connect(ANN, META_TOKEN).await;
    let last = reported(&app).pop().unwrap();
    assert_eq!(last.countries, Vec::<String>::new());
    assert_eq!((last.unknown_numbers, last.phone_numbers), (2, 2));
}

#[tokio::test]
async fn every_connection_of_the_workspace_counts_and_removing_one_reports_again() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    with_indian_and_brazilian_numbers(&app);
    let first = app.connect(ANN, META_TOKEN).await;
    app.connect(ANN, TOKEN_IN).await;
    let both = reported(&app).pop().unwrap();
    assert_eq!(both.countries, ["BR", "IN"]);
    assert_eq!((both.unknown_numbers, both.phone_numbers), (2, 5));

    let id = first.body["connection"]["id"].as_str().unwrap().to_owned();
    let res = app
        .call("DELETE", &format!("/connections/{id}"), Some(ANN), None)
        .await;
    assert_eq!(res.status, 204, "{}", res.raw);
    let after = reported(&app).pop().unwrap();
    assert_eq!(after.countries, ["BR", "IN"]);
    assert_eq!((after.unknown_numbers, after.phone_numbers), (0, 3));
}

#[tokio::test]
async fn a_bus_outage_does_not_fail_the_connection() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    with_indian_and_brazilian_numbers(&app);
    // Currency suggestion and band countries both fail to publish.
    app.bus.fail_next(2);
    let res = app.connect(ANN, TOKEN_IN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
}
