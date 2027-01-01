//! Seam 2: the Budget percentage thresholds follow the Alert Threshold
//! values (Workspace override > admin default > code default), ignoring
//! invalid stored values.

use infra_db::Db;
use serde_json::json;
use shared_entities::budget::{EXCEEDED_PERCENT_KEY, WARNING_PERCENT_KEY};
use spend::data::budget_store::{DbBudgetThresholds, ThresholdDefaultRow, ThresholdOverrideRow};
use spend::domain::repositories::BudgetThresholds;

async fn default_row(db: &Db, key: &str, value: serde_json::Value) {
    db.table::<ThresholdDefaultRow>()
        .put(&ThresholdDefaultRow {
            scope: "global".into(),
            key: key.into(),
            value,
        })
        .await
        .unwrap();
}

async fn override_row(db: &Db, ws: &str, key: &str, value: serde_json::Value) {
    db.table::<ThresholdOverrideRow>()
        .put(&ThresholdOverrideRow {
            workspace_id: ws.into(),
            key: key.into(),
            value,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn budget_percentages_default_to_80_and_100_then_follow_admin_and_workspace_values() {
    let db = Db::memory();
    let store = DbBudgetThresholds::new(db.clone());
    let p = store.percentages("ws-1").await.unwrap();
    assert_eq!((p.warning, p.exceeded), (80, 100));

    default_row(&db, WARNING_PERCENT_KEY, json!(75)).await;
    default_row(&db, EXCEEDED_PERCENT_KEY, json!(95)).await;
    let p = store.percentages("ws-1").await.unwrap();
    assert_eq!((p.warning, p.exceeded), (75, 95));

    override_row(&db, "ws-1", WARNING_PERCENT_KEY, json!(70)).await;
    let p = store.percentages("ws-1").await.unwrap();
    assert_eq!((p.warning, p.exceeded), (70, 95));
    // Another Workspace keeps the admin default.
    let p = store.percentages("ws-2").await.unwrap();
    assert_eq!((p.warning, p.exceeded), (75, 95));

    // Invalid stored values are ignored and fall through.
    override_row(&db, "ws-2", WARNING_PERCENT_KEY, json!(0)).await;
    override_row(&db, "ws-2", EXCEEDED_PERCENT_KEY, json!(250)).await;
    let p = store.percentages("ws-2").await.unwrap();
    assert_eq!((p.warning, p.exceeded), (75, 95));

    // A stored string where an int belongs is ignored too.
    db.table::<ThresholdOverrideRow>()
        .put(&ThresholdOverrideRow {
            workspace_id: "ws-3".into(),
            key: WARNING_PERCENT_KEY.into(),
            value: json!("eighty"),
        })
        .await
        .unwrap();
    let p = store.percentages("ws-3").await.unwrap();
    assert_eq!((p.warning, p.exceeded), (75, 95));
}
