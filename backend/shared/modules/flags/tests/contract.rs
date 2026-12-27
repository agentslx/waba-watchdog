//! Seam 3: feature flags. Per-Workspace value wins over global, global
//! over the catalog default; names outside the catalog are off. Readers
//! cache briefly; writers see changes at once.

use std::time::Duration;

use infra_db::Db;
use infra_flags::{FlagStore, Flags, Scope};
use shared_entities::flags::{FlagDef, FlagScope};

const NAME: &str = "new_dashboard";
const BASIC: &str = "basic_page";
const GLOBAL_ONLY: &str = "maintenance_banner";
const COSTLY: &str = "ai_summary";

const OFF: FlagDef = FlagDef {
    name: NAME,
    default: false,
    scope: FlagScope::Workspace,
    client_visible: true,
    costly: false,
};

static CATALOG: &[FlagDef] = &[
    OFF,
    FlagDef {
        name: "beta_lint",
        ..OFF
    },
    FlagDef {
        name: BASIC,
        default: true,
        ..OFF
    },
    FlagDef {
        name: GLOBAL_ONLY,
        scope: FlagScope::Global,
        client_visible: false,
        ..OFF
    },
    FlagDef {
        name: COSTLY,
        costly: true,
        ..OFF
    },
];

fn ws(id: &str) -> Scope {
    Scope::Workspace(id.to_owned())
}

async fn unset_flags_have_their_default(db: Db) {
    let flags = Flags::new(db, CATALOG);
    assert!(!flags.enabled(NAME, None).await);
    assert!(!flags.enabled(NAME, Some("ws_a")).await);
    assert!(flags.enabled(BASIC, None).await);
    assert!(flags.enabled(BASIC, Some("ws_a")).await);
}

async fn names_outside_the_catalog_are_off_even_when_stored(db: Db) {
    FlagStore::new(db.clone())
        .set("stale_flag", &Scope::Global, Some(true), 1, "u")
        .await
        .unwrap();
    let flags = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);
    assert!(!flags.enabled("stale_flag", None).await);
    assert!(!flags.enabled("stale_flag", Some("ws_a")).await);
}

async fn overrides_beat_the_default(db: Db) {
    let store = FlagStore::new(db.clone());
    store
        .set(BASIC, &Scope::Global, Some(false), 1, "u")
        .await
        .unwrap();
    store
        .set(BASIC, &ws("ws_b"), Some(true), 1, "u")
        .await
        .unwrap();
    let flags = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);
    assert!(!flags.enabled(BASIC, None).await);
    assert!(!flags.enabled(BASIC, Some("ws_a")).await);
    assert!(flags.enabled(BASIC, Some("ws_b")).await);
}

async fn a_global_scope_flag_ignores_workspace_values(db: Db) {
    let store = FlagStore::new(db.clone());
    store
        .set(GLOBAL_ONLY, &ws("ws_b"), Some(true), 1, "u")
        .await
        .unwrap();
    let flags = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);
    assert!(!flags.enabled(GLOBAL_ONLY, Some("ws_b")).await);
}

async fn all_lists_the_catalog_with_effective_values(db: Db) {
    FlagStore::new(db.clone())
        .set(NAME, &ws("ws_b"), Some(true), 1, "u")
        .await
        .unwrap();
    let flags = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);
    let all: Vec<_> = flags
        .all(Some("ws_b"))
        .await
        .into_iter()
        .map(|(d, v)| (d.name, v))
        .collect();
    assert_eq!(
        all,
        vec![
            (NAME, true),
            ("beta_lint", false),
            (BASIC, true),
            (GLOBAL_ONLY, false),
            (COSTLY, false),
        ]
    );
}

async fn workspace_value_wins_over_global(db: Db) {
    let store = FlagStore::new(db.clone());
    store
        .set(NAME, &Scope::Global, Some(true), 100, "user_op")
        .await
        .unwrap();
    store
        .set(NAME, &ws("ws_b"), Some(false), 100, "user_op")
        .await
        .unwrap();
    store
        .set("beta_lint", &ws("ws_c"), Some(true), 100, "user_op")
        .await
        .unwrap();

    let flags = Flags::new(db, CATALOG);
    assert!(flags.enabled(NAME, None).await);
    assert!(flags.enabled(NAME, Some("ws_a")).await);
    assert!(!flags.enabled(NAME, Some("ws_b")).await);
    assert!(flags.enabled("beta_lint", Some("ws_c")).await);
    assert!(!flags.enabled("beta_lint", Some("ws_a")).await);
    assert!(!flags.enabled("beta_lint", None).await);
}

async fn set_returns_the_previous_value_and_none_clears(db: Db) {
    let store = FlagStore::new(db);
    assert_eq!(
        store
            .set(NAME, &Scope::Global, Some(true), 1, "u")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        store
            .set(NAME, &Scope::Global, Some(false), 2, "u")
            .await
            .unwrap(),
        Some(true)
    );
    assert_eq!(
        store.set(NAME, &Scope::Global, None, 3, "u").await.unwrap(),
        Some(false)
    );
    assert!(store.list().await.unwrap().is_empty());
}

async fn lists_every_setting_by_name(db: Db) {
    let store = FlagStore::new(db);
    store
        .set("zeta", &Scope::Global, Some(true), 1, "u")
        .await
        .unwrap();
    store
        .set("alpha", &ws("ws_a"), Some(true), 2, "user_op")
        .await
        .unwrap();
    store
        .set("alpha", &Scope::Global, Some(false), 3, "u")
        .await
        .unwrap();

    let all = store.list().await.unwrap();

    let summary: Vec<_> = all
        .iter()
        .map(|s| (s.name.as_str(), s.scope.clone(), s.enabled))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("alpha", Scope::Global, false),
            ("alpha", ws("ws_a"), true),
            ("zeta", Scope::Global, true),
        ]
    );
    assert_eq!(all[1].updated_at, 2);
    assert_eq!(all[1].updated_by, "user_op");
}

async fn invalid_names_are_refused(db: Db) {
    let store = FlagStore::new(db);
    for bad in ["", "Has Space", "a#b", &"x".repeat(65)] {
        assert!(
            matches!(
                store.set(bad, &Scope::Global, Some(true), 1, "u").await,
                Err(infra_flags::Error::InvalidName(_))
            ),
            "{bad}"
        );
    }
}

/// A staged change is written only together with the rest of its
/// transaction (e.g. the audit entry), and reports the value before.
async fn staged_set_is_all_or_nothing_with_its_transaction(db: Db) {
    use infra_db::Transaction;

    let store = FlagStore::new(db.clone());
    store
        .set(NAME, &Scope::Global, Some(true), 1, "u")
        .await
        .unwrap();

    // Another write of the transaction fails: the flag keeps its value.
    let existing = infra_flags::FlagRow {
        name: NAME.to_owned(),
        scope: "global".to_owned(),
        enabled: true,
        updated_at: 1,
        updated_by: "u".to_owned(),
    };
    let staged = store
        .stage_set(Transaction::new(), NAME, &ws("ws_a"), Some(false), 2, "u")
        .await
        .unwrap();
    assert_eq!(staged.before, None);
    assert!(
        db.transact(staged.tx.put_if_absent(&existing))
            .await
            .is_err()
    );
    assert_eq!(store.get(NAME, &ws("ws_a")).await.unwrap(), None);

    // Committed: the change is there; clearing reports the value before.
    let staged = store
        .stage_set(
            Transaction::new(),
            NAME,
            &Scope::Global,
            Some(false),
            3,
            "u",
        )
        .await
        .unwrap();
    assert_eq!(staged.before, Some(true));
    db.transact(staged.tx).await.unwrap();
    assert_eq!(store.get(NAME, &Scope::Global).await.unwrap(), Some(false));
    let staged = store
        .stage_set(Transaction::new(), NAME, &Scope::Global, None, 4, "u")
        .await
        .unwrap();
    assert_eq!(staged.before, Some(false));
    db.transact(staged.tx).await.unwrap();
    assert_eq!(store.get(NAME, &Scope::Global).await.unwrap(), None);

    // A write between staging and commit fails the commit, so `before`
    // is never stale.
    let staged = store
        .stage_set(Transaction::new(), NAME, &Scope::Global, Some(true), 5, "u")
        .await
        .unwrap();
    store
        .set(NAME, &Scope::Global, Some(false), 6, "other")
        .await
        .unwrap();
    assert!(matches!(
        db.transact(staged.tx).await,
        Err(infra_db::Error::ConditionFailed)
    ));
    assert!(matches!(
        store
            .stage_set(
                Transaction::new(),
                "Bad Name",
                &Scope::Global,
                Some(true),
                7,
                "u"
            )
            .await,
        Err(infra_flags::Error::InvalidName(_))
    ));
}

async fn readers_cache_until_the_ttl_passes(db: Db) {
    let store = FlagStore::new(db.clone());
    let cached = Flags::new(db.clone(), CATALOG).with_ttl(Duration::from_secs(60));
    let fresh = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);

    assert!(!cached.enabled(NAME, None).await);
    store
        .set(NAME, &Scope::Global, Some(true), 1, "u")
        .await
        .unwrap();

    assert!(!cached.enabled(NAME, None).await, "still the cached value");
    assert!(fresh.enabled(NAME, None).await);
}

/// Same table and key as a flag row, but a shape the reader cannot decode:
/// stands in for any read error at the Workspace scope.
#[derive(serde::Serialize, serde::Deserialize)]
struct Unreadable {
    name: String,
    scope: String,
    enabled: String,
}

impl infra_db::Entity for Unreadable {
    const TABLE: &'static str = <infra_flags::FlagRow as infra_db::Entity>::TABLE;
    const INDEXES: &'static [infra_db::Index] = <infra_flags::FlagRow as infra_db::Entity>::INDEXES;
    fn key(&self) -> infra_db::Key {
        infra_db::Key::new(&self.name, &self.scope)
    }
}

async fn a_read_error_is_off_even_when_global_is_on(db: Db) {
    let store = FlagStore::new(db.clone());
    store
        .set(NAME, &Scope::Global, Some(true), 1, "u")
        .await
        .unwrap();
    db.table::<Unreadable>()
        .put(&Unreadable {
            name: NAME.to_owned(),
            scope: "ws_b".to_owned(),
            enabled: "garbage".to_owned(),
        })
        .await
        .unwrap();
    let flags = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);
    assert!(!flags.enabled(NAME, Some("ws_b")).await);
    assert!(flags.enabled(NAME, Some("ws_a")).await);
}

fn unreadable(name: &str, scope: &str) -> Unreadable {
    Unreadable {
        name: name.to_owned(),
        scope: scope.to_owned(),
        enabled: "garbage".to_owned(),
    }
}

/// A read error gives the catalog default (a basic feature keeps
/// working), but a costly flag is off even when set on.
async fn a_read_error_gives_the_default_and_costly_off(db: Db) {
    let store = FlagStore::new(db.clone());
    store
        .set(COSTLY, &Scope::Global, Some(true), 1, "u")
        .await
        .unwrap();
    let table = db.table::<Unreadable>();
    table.put(&unreadable(BASIC, "global")).await.unwrap();
    table.put(&unreadable(COSTLY, "ws_b")).await.unwrap();
    let flags = Flags::new(db, CATALOG).with_ttl(Duration::ZERO);
    assert!(flags.enabled(BASIC, None).await);
    assert!(flags.enabled(BASIC, Some("ws_a")).await);
    assert!(flags.enabled(COSTLY, Some("ws_a")).await);
    assert!(!flags.enabled(COSTLY, Some("ws_b")).await);
}

infra_db::contract_suite!(
    a_read_error_is_off_even_when_global_is_on,
    a_read_error_gives_the_default_and_costly_off,
    unset_flags_have_their_default,
    names_outside_the_catalog_are_off_even_when_stored,
    overrides_beat_the_default,
    a_global_scope_flag_ignores_workspace_values,
    all_lists_the_catalog_with_effective_values,
    workspace_value_wins_over_global,
    set_returns_the_previous_value_and_none_clears,
    lists_every_setting_by_name,
    invalid_names_are_refused,
    readers_cache_until_the_ttl_passes,
    staged_set_is_all_or_nothing_with_its_transaction,
);
