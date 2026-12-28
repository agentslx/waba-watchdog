//! Data layer: tables, repository impls, renderer, Channel sends.

pub mod channels_impl;
pub mod datasources {
    pub mod channel_datasource;
    pub mod db_datasource;
}
pub mod renderer;
pub mod repository_impl;
pub mod sender;
pub mod settings_repository;
