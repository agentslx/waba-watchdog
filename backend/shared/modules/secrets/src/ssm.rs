//! SSM Parameter Store SecureString impl (standard tier, AWS-managed key).
//!
//! Parameter name: `<prefix>/<name>`, e.g. `/waba-watchdog/dev/cipher_master_keys`.
//! Read with decryption on first use, then cached for the process lifetime
//! (one Lambda container). Rotation takes effect on the next cold start.
//!
//! Tested against a fake Parameter Store (`tests/ssm.rs`). Manual check in
//! AWS: `aws ssm get-parameter --with-decryption --name <prefix>/<name>`.

use std::collections::HashMap;

use async_trait::async_trait;
use aws_sdk_ssm::Client;
use tokio::sync::RwLock;

use crate::{Error, Secrets};

pub struct SsmSecrets {
    client: Client,
    prefix: String,
    cache: RwLock<HashMap<String, String>>,
}

impl SsmSecrets {
    /// Client from the default AWS config chain.
    pub async fn from_env(prefix: impl Into<String>) -> Self {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::from_client(Client::new(&config), prefix)
    }

    pub fn from_client(client: Client, prefix: impl Into<String>) -> Self {
        Self {
            client,
            prefix: prefix.into().trim_end_matches('/').to_owned(),
            cache: RwLock::new(HashMap::new()),
        }
    }
}

#[async_trait]
impl Secrets for SsmSecrets {
    async fn get(&self, name: &str) -> Result<String, Error> {
        if let Some(value) = self.cache.read().await.get(name) {
            return Ok(value.clone());
        }
        let output = self
            .client
            .get_parameter()
            .name(format!("{}/{name}", self.prefix))
            .with_decryption(true)
            .send()
            .await
            .map_err(|err| {
                let err = err.into_service_error();
                if err.is_parameter_not_found() {
                    Error::NotFound(name.to_owned())
                } else {
                    // Error text never carries the value.
                    Error::Backend(err.to_string())
                }
            })?;
        let value = output
            .parameter()
            .and_then(|p| p.value())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| Error::NotFound(name.to_owned()))?
            .to_owned();
        self.cache
            .write()
            .await
            .insert(name.to_owned(), value.clone());
        Ok(value)
    }
}
