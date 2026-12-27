//! Allowed: own domain, shared entities, serde, tracing, pure std. Comments
//! may name infra_db, crate::data or SystemTime without failing the check.
use std::collections::HashMap;
use std::time::Duration;

use crate::domain::{
    entities::thing::Thing,
    repositories::{ThingRepository, StorageError},
};
use crate::{domain::entities::other::Other, self as _};
use super::super::entities::config_value::ConfigValue;
use shared_entities::UserId;
use shared_entities::workspace::WorkspaceId;

pub fn run(_: &HashMap<UserId, Thing>, _: &dyn ThingRepository, _: ConfigValue, _: Duration, _: WorkspaceId, _: Other) -> Result<(), StorageError> {
    tracing::info!("ran");
    Ok(())
}
