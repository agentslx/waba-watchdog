//! Entities shared across features (one file per entity, e.g. `user.rs`).
//!
//! Domain code: no infra crates, no I/O. Feature-private entities stay in
//! `features/<domain>/src/domain/entities/`.

pub mod observation;
pub mod user;

pub use user::{User, UserId};
