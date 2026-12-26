//! Dev-only: create a Meta App Connection and print its webhook URL and
//! plain verify token once. Used by `seed-connection` (persistent db) and by
//! `main.rs` when it runs locally on the in-memory db with `META_APP_SECRET`.
//! Never runs on Lambda.

use crate::Infra;
use crate::data::repository_impl::NewConnection;

pub struct SeedOptions {
    pub workspace_id: String,
    pub app_id: String,
    pub app_secret: String,
    pub system_user_token: Option<String>,
    /// Public base URL (local server or tunnel), no trailing slash.
    pub base_url: String,
}

impl SeedOptions {
    /// From env: `META_APP_SECRET` (required), `META_APP_ID`,
    /// `META_SYSTEM_USER_TOKEN`, `SEED_WORKSPACE_ID`, `PUBLIC_BASE_URL`.
    /// `None` when `META_APP_SECRET` is not set.
    pub fn from_env() -> Option<Self> {
        let var = |name| std::env::var(name).ok().filter(|v: &String| !v.is_empty());
        Some(Self {
            app_secret: var("META_APP_SECRET")?,
            app_id: var("META_APP_ID").unwrap_or_else(|| "dev-app".to_owned()),
            system_user_token: var("META_SYSTEM_USER_TOKEN"),
            workspace_id: var("SEED_WORKSPACE_ID").unwrap_or_else(|| "ws-dev".to_owned()),
            base_url: var("PUBLIC_BASE_URL")
                .unwrap_or_else(|| "http://localhost:8081".to_owned())
                .trim_end_matches('/')
                .to_owned(),
        })
    }
}

/// Creates the connection and prints URL + verify token to stdout (not logs).
pub async fn seed(infra: &Infra, options: SeedOptions) -> Result<(), infra_runtime::Error> {
    let created = infra
        .connections()
        .create(NewConnection {
            workspace_id: options.workspace_id.clone(),
            app_id: options.app_id,
            app_secret: options.app_secret,
            system_user_token: options.system_user_token,
        })
        .await?;
    println!(
        "Meta App Connection created (workspace {})",
        options.workspace_id
    );
    println!("  connection id: {}", created.connection_id);
    println!(
        "  callback URL:  {}/webhooks/meta/{}",
        options.base_url, created.connection_id
    );
    println!(
        "  verify token:  {}  (shown once, stored hashed)",
        created.verify_token
    );
    Ok(())
}
