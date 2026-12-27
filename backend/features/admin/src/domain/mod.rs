//! Admin use cases. No infra, web or I/O crates here (layer rule).

pub mod entities {
    pub mod directory;
    pub mod ops;
}
pub mod repositories;
pub mod usecases {
    pub mod details;
    pub mod flags;
    pub mod health;
    pub mod search_users;
    pub mod search_workspaces;
}
