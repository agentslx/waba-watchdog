//! Shared test helpers: signals, a fake Channel directory and a scripted
//! sender for Seam 2; the Seam-1 harness lives in `seam1.rs`.
#![allow(dead_code)]

pub mod seam1;

use std::collections::VecDeque;
use std::sync::Mutex;

use alerts::domain::entities::channel::{Address, Channel, ResolvedChannel};
use alerts::domain::entities::delivery::SendOutcome;
use alerts::domain::entities::message::OutgoingMessage;
use alerts::domain::repositories::{
    AlertSender, ChannelDirectory, DeliveryHealth, StoreError, WorkspaceDirectory,
};
use async_trait::async_trait;
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

/// 2027-01-15T10:00:00Z
pub const T0: i64 = 1_800_007_200;
pub const WS: &str = "ws-1";

pub fn signal(kind: ReclassificationKind, to: &str, revision: u32) -> ReclassificationDetected {
    ReclassificationDetected {
        workspace_id: WS.into(),
        waba_id: "1001".into(),
        template_id: "3001".into(),
        template_name: "order_update".into(),
        language: Some("en_US".into()),
        kind,
        from_category: Some("UTILITY".into()),
        to_category: to.into(),
        applies_at: None,
        detected_at: T0,
        revision,
        first_seen: false,
        cost_impact: None,
        cost_impact_unknown: None,
    }
}

pub fn impending(revision: u32) -> ReclassificationDetected {
    signal(ReclassificationKind::Impending, "MARKETING", revision)
}

pub fn applied(revision: u32) -> ReclassificationDetected {
    signal(ReclassificationKind::Applied, "MARKETING", revision)
}

/// The owner email Channel, owner `owner@acme.example` speaking `locale`.
pub struct OwnerOnly {
    pub email: Option<String>,
    pub locale: Option<String>,
}

impl OwnerOnly {
    pub fn new(locale: Option<&str>) -> Self {
        Self {
            email: Some("owner@acme.example".into()),
            locale: locale.map(Into::into),
        }
    }
}

#[async_trait]
impl ChannelDirectory for OwnerOnly {
    async fn channels(&self, _ws: &str) -> Result<Vec<Channel>, StoreError> {
        Ok(vec![Channel::owner_email()])
    }

    async fn resolve(&self, _ws: &str, id: &str) -> Result<Option<ResolvedChannel>, StoreError> {
        Ok((id == Channel::owner_email().id)
            .then_some(())
            .and(self.email.clone())
            .map(|to| ResolvedChannel {
                channel: Channel::owner_email(),
                address: Address::Email { to },
                recipient_locale: self.locale.clone(),
            }))
    }
}

pub struct Utc;

#[async_trait]
impl WorkspaceDirectory for Utc {
    async fn workspace_of(&self, _user: &str) -> Result<Option<String>, StoreError> {
        Ok(Some(WS.into()))
    }

    async fn timezone(&self, _ws: &str) -> Result<String, StoreError> {
        Ok("UTC".into())
    }
}

/// Answers each send with the next scripted outcome (then `Delivered`).
#[derive(Default)]
pub struct ScriptedSender {
    pub outcomes: Mutex<VecDeque<SendOutcome>>,
    pub sent: Mutex<Vec<(Address, OutgoingMessage)>>,
}

impl ScriptedSender {
    pub fn then(self, outcome: SendOutcome) -> Self {
        self.outcomes.lock().unwrap().push_back(outcome);
        self
    }

    pub fn sent(&self) -> Vec<(Address, OutgoingMessage)> {
        self.sent.lock().unwrap().clone()
    }
}

#[async_trait]
impl AlertSender for ScriptedSender {
    async fn send(&self, to: &Address, message: &OutgoingMessage) -> SendOutcome {
        let outcome = self
            .outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(SendOutcome::Delivered);
        if outcome == SendOutcome::Delivered {
            self.sent
                .lock()
                .unwrap()
                .push((to.clone(), message.clone()));
        }
        outcome
    }
}

#[derive(Default)]
pub struct CountingHealth(pub Mutex<u32>);

#[async_trait]
impl DeliveryHealth for CountingHealth {
    async fn failed(&self) {
        *self.0.lock().unwrap() += 1;
    }
}

impl CountingHealth {
    pub fn count(&self) -> u32 {
        *self.0.lock().unwrap()
    }
}
