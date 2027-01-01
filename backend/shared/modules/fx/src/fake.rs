//! In-memory fake FX source for tests (feature `fake`): rates are injected
//! per date and every call is recorded.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::{DailyRates, Error, FxRates};

#[derive(Clone, Default)]
pub struct FakeFx {
    inner: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    rates: HashMap<String, BTreeMap<String, String>>,
    calls: Vec<String>,
    fail_next: usize,
}

impl FakeFx {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the rates for one date (`1 EUR = rate` units of each currency).
    pub fn set_rates(&self, date: &str, rates: &[(&str, &str)]) {
        let map = rates
            .iter()
            .map(|(code, rate)| ((*code).to_owned(), (*rate).to_owned()))
            .collect();
        self.lock().rates.insert(date.to_owned(), map);
    }

    /// The next `n` calls fail as unavailable.
    pub fn fail_next(&self, n: usize) {
        self.lock().fail_next = n;
    }

    /// Dates requested so far, in order.
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[async_trait]
impl FxRates for FakeFx {
    async fn daily(&self, date: &str) -> Result<DailyRates, Error> {
        let mut state = self.lock();
        state.calls.push(date.to_owned());
        if state.fail_next > 0 {
            state.fail_next -= 1;
            return Err(Error::Unavailable("fake FX failure".into()));
        }
        let rates = state
            .rates
            .get(date)
            .cloned()
            .ok_or_else(|| Error::Unavailable(format!("no fake FX rates for {date}")))?;
        Ok(DailyRates {
            date: date.to_owned(),
            rates,
        })
    }
}
