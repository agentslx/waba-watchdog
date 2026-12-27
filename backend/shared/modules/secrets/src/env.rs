use async_trait::async_trait;

use crate::{Error, Secrets};

/// Reads `<PREFIX><NAME>` from process env (`NAME` = upper snake case).
#[derive(Debug, Default, Clone)]
pub struct EnvSecrets {
    prefix: String,
}

impl EnvSecrets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_prefix(prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
        }
    }

    fn var_name(&self, name: &str) -> String {
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect();
        format!("{}{name}", self.prefix)
    }
}

#[async_trait]
impl Secrets for EnvSecrets {
    async fn get(&self, name: &str) -> Result<String, Error> {
        match std::env::var(self.var_name(name)) {
            Ok(value) if !value.is_empty() => Ok(value),
            _ => Err(Error::NotFound(name.to_owned())),
        }
    }
}
