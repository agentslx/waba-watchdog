//! Allowed: own domain, shared entities, serde, tracing. Comments may name
//! infra_db or crate::data without failing the check.
use std::collections::HashMap;

use crate::domain::{
    entities::thing::Thing,
    repositories::{ThingRepository, StorageError},
};
use super::super::entities::config_value::ConfigValue;
use shared_entities::UserId;

pub fn run(_: &HashMap<UserId, Thing>, _: &dyn ThingRepository, _: ConfigValue) -> Result<(), StorageError> {
    tracing::info!("ran");
    Ok(())
}
