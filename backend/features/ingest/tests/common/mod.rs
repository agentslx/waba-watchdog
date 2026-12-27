//! Seam-1 harness: in-memory db, test keyring, one seeded Meta App Connection.

#![allow(dead_code)]

pub mod connections;

use std::sync::Arc;

use axum::Router;
use infra_cipher::Keyring;
use infra_db::Db;
use infra_event_bus::MemoryBus;
use ingest::Infra;
use ingest::data::repository_impl::NewConnection;
use ingest::domain::entities::recipient::PhoneHashKey;

/// Fake values, test only.
pub const APP_SECRET: &str = "fake-app-secret-for-tests";
pub const WORKSPACE_ID: &str = "ws-test";
pub const TEST_KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
pub const TEST_PHONE_HASH_KEY: &str = "1:BAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQ=";

pub fn phone_hash_key() -> PhoneHashKey {
    PhoneHashKey::parse(TEST_PHONE_HASH_KEY).unwrap()
}

/// The pseudonym ingest stores and publishes for Meta's message id `raw`
/// in the test Workspace.
pub fn wamid(raw: &str) -> String {
    phone_hash_key().message_id_hash(WORKSPACE_ID, raw)
}

pub struct Harness {
    pub db: Db,
    /// Records every published Observation (`infra.bus` points to it).
    pub bus: MemoryBus,
    pub infra: Infra,
    pub connection_id: String,
    pub verify_token: String,
}

impl Harness {
    pub async fn new() -> Self {
        let db = Db::memory();
        let bus = MemoryBus::new();
        let infra = Infra {
            db: db.clone(),
            cipher: Arc::new(Keyring::parse(TEST_KEYRING).unwrap()),
            bus: Arc::new(bus.clone()),
            phone_hash_key: Arc::new(phone_hash_key()),
            // Wall clock: the in-memory db applies TTL against real time.
            clock: Arc::new(infra_clock::SystemClock),
            verifier: Arc::new(infra_auth::testing::FakeTokenVerifier::new()),
            // Webhook tests never call Meta.
            graph: infra_meta_graph::GraphClient::new(
                infra_http::client(infra_http::DEFAULT_TIMEOUT),
                "http://127.0.0.1:9",
            ),
            flags: Arc::new(infra_flags::Flags::new(db.clone(), &[])),
            tech_provider: None,
        };
        let created = infra
            .connections()
            .create(NewConnection {
                workspace_id: WORKSPACE_ID.to_owned(),
                app_id: "fake-app-id".to_owned(),
                app_secret: APP_SECRET.to_owned(),
                system_user_token: None,
            })
            .await
            .unwrap();
        Harness {
            db,
            bus,
            infra,
            connection_id: created.connection_id,
            verify_token: created.verify_token,
        }
    }

    pub fn app(&self) -> Router {
        ingest::app(self.infra.clone())
    }

    /// A second connection in the same store, with its own secret.
    pub async fn add_connection(&self, app_secret: &str) -> (String, String) {
        let created = self
            .infra
            .connections()
            .create(NewConnection {
                workspace_id: "ws-other".to_owned(),
                app_id: "fake-app-id-2".to_owned(),
                app_secret: app_secret.to_owned(),
                system_user_token: Some("fake-system-user-token".to_owned()),
            })
            .await
            .unwrap();
        (created.connection_id, created.verify_token)
    }
}
