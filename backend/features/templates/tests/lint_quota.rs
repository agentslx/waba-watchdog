//! Seam 2: counting Lints against a fixed monthly limit (`reserve_lint`),
//! also under concurrent Lints of one Workspace.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use shared_entities::entitlements::Limit;
use templates::domain::repositories::{LintUsageRepository, StoreError};
use templates::domain::usecases::lint_template::{Reserved, reserve_lint};

/// Atomic per-key counter that yields between calls, so concurrent
/// reservations interleave.
#[derive(Default, Clone)]
struct Counter(Arc<Mutex<HashMap<(String, String), i64>>>);

#[async_trait]
impl LintUsageRepository for Counter {
    async fn used(&self, ws: &str, period: &str) -> Result<u64, StoreError> {
        let map = self.0.lock().unwrap();
        Ok(map.get(&(ws.into(), period.into())).copied().unwrap_or(0) as u64)
    }

    async fn add(&self, ws: &str, period: &str, delta: i64, _: i64) -> Result<u64, StoreError> {
        tokio::task::yield_now().await;
        let mut map = self.0.lock().unwrap();
        let v = map.entry((ws.into(), period.into())).or_insert(0);
        *v += delta;
        Ok((*v).max(0) as u64)
    }
}

#[tokio::test]
async fn lints_are_counted_until_the_limit_then_refused_without_counting() {
    let usage = Counter::default();
    let reserve = || reserve_lint(&usage, "ws_1", "2027-01", Limit::Count(2), 0);
    assert_eq!(reserve().await.unwrap(), Reserved::Counted(1));
    assert_eq!(reserve().await.unwrap(), Reserved::Counted(2));
    assert_eq!(reserve().await.unwrap(), Reserved::LimitReached(2));
    assert_eq!(usage.used("ws_1", "2027-01").await.unwrap(), 2);
    // Another month and another Workspace start from zero.
    assert_eq!(
        reserve_lint(&usage, "ws_1", "2027-02", Limit::Count(2), 0)
            .await
            .unwrap(),
        Reserved::Counted(1)
    );
    assert_eq!(
        reserve_lint(&usage, "ws_2", "2027-01", Limit::Count(2), 0)
            .await
            .unwrap(),
        Reserved::Counted(1)
    );
}

#[tokio::test]
async fn unlimited_and_custom_plans_are_never_refused() {
    let usage = Counter::default();
    for limit in [Limit::Unlimited, Limit::Custom] {
        for _ in 0..5 {
            let r = reserve_lint(&usage, "ws_1", "2027-01", limit, 0)
                .await
                .unwrap();
            assert!(matches!(r, Reserved::Counted(_)));
        }
    }
    assert_eq!(usage.used("ws_1", "2027-01").await.unwrap(), 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_lints_never_pass_the_limit() {
    let usage = Counter::default();
    let tasks: Vec<_> = (0..40)
        .map(|_| {
            let usage = usage.clone();
            tokio::spawn(async move {
                reserve_lint(&usage, "ws_1", "2027-01", Limit::Count(10), 0)
                    .await
                    .unwrap()
            })
        })
        .collect();
    let mut counted = 0;
    for t in tasks {
        if matches!(t.await.unwrap(), Reserved::Counted(_)) {
            counted += 1;
        }
    }
    assert!(counted <= 10, "{counted} Lints passed a limit of 10");
    assert!(counted >= 1);
    assert_eq!(usage.used("ws_1", "2027-01").await.unwrap(), counted);
}
