//! Alerts domain: Alerts from signals (dedupe, supersede), Playbooks,
//! Channels and routing, outbox delivery with retries. No infra, web or
//! I/O crates here (layer rule).

pub mod entities {
    pub mod action_webhook;
    pub mod alert;
    pub mod channel;
    pub mod delivery;
    pub mod message;
    pub mod playbook;
    pub mod playbook_content;
    pub mod telegram_link;
    pub mod threshold;
}
pub mod repositories;
pub mod usecases {
    pub mod deliver;
    pub mod manage_alert;
    pub mod manage_channels;
    pub mod playbook;
    pub mod raise_alert;
    pub mod thresholds;
}
