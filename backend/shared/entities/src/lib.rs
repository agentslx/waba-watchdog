//! Entities shared across features (one file per entity, e.g. `user.rs`).
//!
//! Domain code: no infra crates, no I/O. Feature-private entities stay in
//! `features/<domain>/src/domain/entities/`.

pub mod appeal_pack;
pub mod budget;
pub mod cost_impact;
pub mod email_policy;
pub mod entitlements;
pub mod flag_catalog;
pub mod flags;
pub mod frequency_cap;
pub mod lint;
pub mod observation;
pub mod phone_quality;
pub mod reclassification;
pub mod regional_band;
pub mod user;
pub mod workspace;

pub use user::{User, UserId};
