//! `MemoryBus` extras: in-process subscribers and test helpers.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventBus, EventHandler, Filter, HandlerError, MemoryBus};
use serde_json::json;

#[derive(Default)]
struct Recorder {
    seen: Mutex<Vec<String>>,
    fail: bool,
}

#[async_trait]
impl EventHandler for Recorder {
    async fn handle(&self, envelope: Envelope) -> Result<(), HandlerError> {
        self.seen.lock().unwrap().push(envelope.event_type);
        if self.fail {
            return Err("handler failed".into());
        }
        Ok(())
    }
}

fn event(event_type: &str) -> Envelope {
    Envelope::new(event_type, 1, 1, &json!({})).unwrap()
}

#[tokio::test]
async fn subscriber_gets_only_matching_event_types() {
    let bus = MemoryBus::new();
    let recorder = Arc::new(Recorder::default());
    bus.subscribe(Filter::event_types(["a", "c"]), recorder.clone());

    for t in ["a", "b", "c"] {
        bus.publish(&event(t)).await.unwrap();
    }

    assert_eq!(*recorder.seen.lock().unwrap(), ["a", "c"]);
}

#[tokio::test]
async fn failing_subscriber_does_not_fail_publish() {
    let bus = MemoryBus::new();
    let failing = Arc::new(Recorder {
        fail: true,
        ..Default::default()
    });
    let other = Arc::new(Recorder::default());
    bus.subscribe(Filter::all(), failing.clone());
    bus.subscribe(Filter::all(), other.clone());

    bus.publish(&event("a")).await.unwrap();

    assert_eq!(failing.seen.lock().unwrap().len(), 1);
    assert_eq!(other.seen.lock().unwrap().len(), 1);
    assert_eq!(bus.published().len(), 1);
}

#[tokio::test]
async fn published_of_and_clear() {
    let bus = MemoryBus::new();
    let clone = bus.clone();
    for t in ["a", "b", "a"] {
        clone.publish(&event(t)).await.unwrap();
    }

    assert_eq!(bus.published_of("a").len(), 2);
    bus.clear();
    assert!(bus.published().is_empty());
}
