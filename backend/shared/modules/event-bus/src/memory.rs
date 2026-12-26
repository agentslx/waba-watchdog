//! In-process bus: records every published event; optionally calls
//! in-process subscribers. Cheap to clone (shared state).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::{Envelope, Error, EventBus, EventHandler, Filter};

#[derive(Clone, Default)]
pub struct MemoryBus {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    published: Vec<Envelope>,
    subscribers: Vec<(Filter, Arc<dyn EventHandler>)>,
}

impl MemoryBus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Calls `handler` for every later matching publish, inline (the
    /// publisher awaits it). A handler error is logged, not returned: as on
    /// SNS, a subscriber failure never fails the publisher.
    pub fn subscribe(&self, filter: Filter, handler: Arc<dyn EventHandler>) {
        self.lock().subscribers.push((filter, handler));
    }

    /// All events published so far, in order.
    pub fn published(&self) -> Vec<Envelope> {
        self.lock().published.clone()
    }

    /// Published events of one `event_type`, in order.
    pub fn published_of(&self, event_type: &str) -> Vec<Envelope> {
        self.lock()
            .published
            .iter()
            .filter(|e| e.event_type == event_type)
            .cloned()
            .collect()
    }

    /// Forgets recorded events (subscribers stay).
    pub fn clear(&self) {
        self.lock().published.clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[async_trait]
impl EventBus for MemoryBus {
    async fn publish(&self, envelope: &Envelope) -> Result<(), Error> {
        envelope.checked_json()?;
        let handlers: Vec<Arc<dyn EventHandler>> = {
            let mut inner = self.lock();
            inner.published.push(envelope.clone());
            inner
                .subscribers
                .iter()
                .filter(|(filter, _)| filter.matches(envelope))
                .map(|(_, handler)| handler.clone())
                .collect()
        };
        for handler in handlers {
            if let Err(err) = handler.handle(envelope.clone()).await {
                tracing::error!(
                    event_type = %envelope.event_type,
                    event_id = %envelope.id,
                    error = %err,
                    "in-process event handler failed"
                );
            }
        }
        Ok(())
    }
}
