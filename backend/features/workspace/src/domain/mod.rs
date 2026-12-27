//! Pure domain: entities, use cases, repository traits. No infra crates,
//! no I/O, no web types. Enforced by `backend/scripts/check-layers.sh`.

pub mod entities {
    pub mod profile;
    pub use shared_entities::email_policy;
    pub mod member;
    pub mod workspace;
}
pub mod repositories;
pub mod usecases {
    pub mod provision_profile;
    pub mod update_settings;
}
