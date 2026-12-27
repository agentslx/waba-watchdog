//! Repository implementations. Member rows belong to the `workspace`
//! feature and are read through its `directory` read model; audit entries
//! belong to `infra-audit`.

pub mod datasources {
    pub mod db_datasource;
}
pub mod repository_impl;
