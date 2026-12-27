//! Pure domain: entities, use cases, ports. No infra crates, no I/O, no web
//! types. Enforced by `backend/scripts/check-layers.sh`.

pub mod entities {
    pub mod login_code;
    pub mod mfa;
    pub mod oidc;
    pub mod session;
    pub mod user;
}
pub mod repositories;
pub mod usecases {
    pub mod mfa;
    pub mod oidc_login;
    pub mod request_code;
    pub mod sessions;
    pub mod set_admin;
    pub mod verify_code;
}
