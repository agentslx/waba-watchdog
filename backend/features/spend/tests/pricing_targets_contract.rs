//! Contract test: spend reads the connection and connected-WABA rows that
//! ingest writes. If ingest changes those row shapes, this test breaks.

use std::sync::Arc;

use infra_cipher::{Aad, Cipher, Keyring};
use infra_db::Db;
use ingest::data::datasources::db_datasource::{
    ConnectedWabaRow as IngestWabaRow, MetaAppConnectionRow as IngestConnectionRow,
};
use spend::data::pricing_targets::DbPricingTargets;
use spend::domain::entities::meta_spend::SourceMode;
use spend::domain::repositories::PricingTargets;

const TEST_KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const META_TOKEN: &str = "EAAFakeSystemUserTokenContract01abcd";

async fn seed_ingest_rows(db: &Db, cipher: Arc<dyn Cipher>, data_mode: &str) {
    let workspace_id = "ws-contract";
    let connection_id = "conn-contract";
    let aad = Aad::new(&[workspace_id, connection_id, "system_user_token"]);
    let sealed = cipher.seal(META_TOKEN.as_bytes(), &aad).unwrap();
    db.table::<IngestConnectionRow>()
        .put(&IngestConnectionRow {
            connection_id: connection_id.to_owned(),
            workspace_id: workspace_id.to_owned(),
            data_mode: data_mode.to_owned(),
            app_id: None,
            app_secret: None,
            system_user_token: Some(sealed),
            token_hint: Some("abcd".to_owned()),
            verify_token_sha256: None,
            created_at: 1,
            token_updated_at: None,
            webhook_configured_at: None,
        })
        .await
        .unwrap();
    db.table::<IngestWabaRow>()
        .put(&IngestWabaRow {
            connection_id: connection_id.to_owned(),
            waba_id: "1001".to_owned(),
            workspace_id: workspace_id.to_owned(),
            name: Some("Acme Support".to_owned()),
            currency: Some("EUR".to_owned()),
            timezone_id: Some("1".to_owned()),
            template_count: 3,
            discovered_at: 1,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn ingest_rows_are_read_by_spend_pricing_targets() {
    let db = Db::memory();
    let cipher = Arc::new(Keyring::parse(TEST_KEYRING).unwrap());
    seed_ingest_rows(&db, cipher.clone(), "polling").await;

    let (page, next) = DbPricingTargets::new(db, cipher).page(None).await.unwrap();
    assert!(next.is_none());
    assert_eq!(page.len(), 1, "one connected WABA target");
    let target = &page[0];
    assert_eq!(target.workspace_id, "ws-contract");
    assert_eq!(target.connection_id, "conn-contract");
    assert_eq!(target.waba_id, "1001");
    assert_eq!(target.mode, SourceMode::Polling);
    assert_eq!(target.currency.as_deref(), Some("EUR"));
    assert_eq!(target.token.expose(), META_TOKEN);
}

#[tokio::test]
async fn unknown_ingest_data_mode_is_read_as_webhook() {
    let db = Db::memory();
    let cipher = Arc::new(Keyring::parse(TEST_KEYRING).unwrap());
    seed_ingest_rows(&db, cipher.clone(), "legacy-unknown").await;

    let (page, _) = DbPricingTargets::new(db, cipher).page(None).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].mode, SourceMode::Webhook);
}
