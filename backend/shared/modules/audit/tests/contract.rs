//! Seam 3: the audit log keeps who/when/what/before/after/reason, lists
//! newest first (all, or one Workspace), pages with opaque cursors, and can
//! join a caller's transaction (all-or-nothing with the change it audits).

use infra_audit::{Actor, AuditEntry, AuditLog, AuditQuery};
use infra_db::{Db, Entity, Key, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

fn entry(at: i64, ws: Option<&str>, action: &str) -> AuditEntry {
    AuditEntry::new(
        at,
        Actor::new("user_op", "op@watchdog.example"),
        action,
        "plan",
    )
    .workspace(ws)
    .change(json!({"plan": "free"}), json!({"plan": "pro"}))
    .reason(Some("pilot customer".to_owned()))
}

async fn lists_newest_first_with_every_field(db: Db) {
    let log = AuditLog::new(db);
    log.record(&entry(100, Some("ws_a"), "billing.override.set"))
        .await
        .unwrap();
    log.record(&entry(200, None, "flag.set")).await.unwrap();

    let page = log.list(&AuditQuery::all(10)).await.unwrap();

    let actions: Vec<_> = page.items.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(actions, vec!["flag.set", "billing.override.set"]);
    let e = &page.items[1];
    assert_eq!(e.at, 100);
    assert_eq!(e.actor.id, "user_op");
    assert_eq!(e.actor.email, "op@watchdog.example");
    assert_eq!(e.workspace_id.as_deref(), Some("ws_a"));
    assert_eq!(e.target, "plan");
    assert_eq!(e.before, json!({"plan": "free"}));
    assert_eq!(e.after, json!({"plan": "pro"}));
    assert_eq!(e.reason.as_deref(), Some("pilot customer"));
    assert!(!e.id.is_empty());
    assert!(page.next.is_none());
}

async fn lists_one_workspace(db: Db) {
    let log = AuditLog::new(db);
    log.record(&entry(100, Some("ws_a"), "a1")).await.unwrap();
    log.record(&entry(150, Some("ws_b"), "b1")).await.unwrap();
    log.record(&entry(200, Some("ws_a"), "a2")).await.unwrap();

    let page = log.list(&AuditQuery::workspace("ws_a", 10)).await.unwrap();

    let actions: Vec<_> = page.items.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(actions, vec!["a2", "a1"]);
}

async fn pages_without_gaps_and_refuses_bad_cursors(db: Db) {
    let log = AuditLog::new(db);
    for i in 0..5 {
        log.record(&entry(100 + i, None, &format!("e{i}")))
            .await
            .unwrap();
    }
    let mut seen = Vec::new();
    let mut q = AuditQuery::all(2);
    loop {
        let page = log.list(&q).await.unwrap();
        seen.extend(page.items.into_iter().map(|e| e.action));
        match page.next {
            Some(c) => q = AuditQuery::all(2).after(c),
            None => break,
        }
    }
    assert_eq!(seen, vec!["e4", "e3", "e2", "e1", "e0"]);

    let bad = log.list(&AuditQuery::all(2).after("%%%".to_owned())).await;
    assert!(matches!(bad, Err(infra_audit::Error::InvalidCursor)));
}

#[derive(Serialize, Deserialize)]
struct Thing {
    id: String,
}
impl Entity for Thing {
    const TABLE: &'static str = "audit_test_thing";
    fn key(&self) -> Key {
        Key::single(&self.id)
    }
}

async fn joins_the_callers_transaction(db: Db) {
    let log = AuditLog::new(db.clone());
    let thing = Thing { id: "t1".into() };
    db.table::<Thing>().put(&thing).await.unwrap();

    // The change fails (thing exists), so the audit entry is not written.
    let tx = log.stage(
        Transaction::new().put_if_absent(&thing),
        &entry(100, None, "x"),
    );
    assert!(db.transact(tx).await.is_err());
    assert!(
        log.list(&AuditQuery::all(10))
            .await
            .unwrap()
            .items
            .is_empty()
    );

    let tx = log.stage(Transaction::new().put(&thing), &entry(100, None, "y"));
    db.transact(tx).await.unwrap();
    assert_eq!(log.list(&AuditQuery::all(10)).await.unwrap().items.len(), 1);
}

infra_db::contract_suite!(
    lists_newest_first_with_every_field,
    lists_one_workspace,
    pages_without_gaps_and_refuses_bad_cursors,
    joins_the_callers_transaction,
);
