//! Recording fake for Seam-1 tests: stores every send, can be scripted to fail.

use std::collections::VecDeque;
use std::sync::Mutex;

use async_trait::async_trait;

use crate::{DeliveryError, Destination, Notification, Notifier};

#[derive(Default)]
pub struct RecordingNotifier {
    sent: Mutex<Vec<(Destination, Notification)>>,
    failures: Mutex<VecDeque<DeliveryError>>,
}

impl RecordingNotifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// The next send fails with `error` (queued, one per call).
    pub fn fail_next(&self, error: DeliveryError) {
        self.failures.lock().unwrap().push_back(error);
    }

    /// Delivered notifications, in order (failed sends are not included).
    pub fn sent(&self) -> Vec<(Destination, Notification)> {
        self.sent.lock().unwrap().clone()
    }
}

#[async_trait]
impl Notifier for RecordingNotifier {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        if let Some(error) = self.failures.lock().unwrap().pop_front() {
            return Err(error);
        }
        self.sent.lock().unwrap().push((to.clone(), n.clone()));
        Ok(())
    }
}
