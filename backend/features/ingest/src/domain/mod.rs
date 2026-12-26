//! Pure domain: entities, use cases, repository traits. No infra crates,
//! no I/O, no web types. Enforced by `backend/scripts/check-layers.sh`.

pub mod entities;
pub mod repositories;
pub mod usecases;
