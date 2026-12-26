//! `WorkspaceDirectory` over the `workspace` Lambda's public API: forwards
//! the caller's bearer token to `GET /workspace` (which also provisions on
//! first call). No new trust: `workspace` checks the token itself.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;

use crate::domain::repositories::{CallerWorkspace, DirectoryError, WorkspaceDirectory};

const TIMEOUT: Duration = Duration::from_secs(5);

pub struct WorkspaceApi {
    base_url: String,
    client: Client,
}

impl WorkspaceApi {
    pub fn new(base_url: impl Into<String>) -> Self {
        let client = Client::builder()
            .timeout(TIMEOUT)
            .connect_timeout(TIMEOUT)
            .user_agent(concat!("waba-watchdog-billing/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("static reqwest config is valid");
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            client,
        }
    }
}

#[derive(Deserialize)]
struct AccountBody {
    workspace: WorkspaceBody,
}

#[derive(Deserialize)]
struct WorkspaceBody {
    id: String,
    created_at: i64,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
}

#[async_trait]
impl WorkspaceDirectory for WorkspaceApi {
    async fn caller_workspace(
        &self,
        bearer_token: &str,
    ) -> Result<CallerWorkspace, DirectoryError> {
        let res = self
            .client
            .get(format!("{}/workspace", self.base_url))
            .bearer_auth(bearer_token)
            .send()
            .await
            .map_err(|e| DirectoryError::Unavailable(e.without_url().to_string()))?;
        let status = res.status();
        if status.is_success() {
            let body: AccountBody = res
                .json()
                .await
                .map_err(|e| DirectoryError::Unavailable(e.without_url().to_string()))?;
            return Ok(CallerWorkspace {
                workspace_id: body.workspace.id,
                created_at: body.workspace.created_at,
            });
        }
        if matches!(status.as_u16(), 401 | 403) {
            let code = res
                .json::<ErrorBody>()
                .await
                .map(|b| b.code)
                .unwrap_or_else(|_| "forbidden".to_owned());
            return Err(DirectoryError::Refused {
                status: status.as_u16(),
                code,
            });
        }
        Err(DirectoryError::Unavailable(format!(
            "workspace API answered {status}"
        )))
    }
}
