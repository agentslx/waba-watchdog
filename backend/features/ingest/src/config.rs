//! Runtime config, read from env in `main.rs`. Tests build it directly.

pub struct Config {
    /// Token Meta must echo in `hub.verify_token` (`META_WEBHOOK_VERIFY_TOKEN`).
    pub verify_token: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let verify_token = std::env::var("META_WEBHOOK_VERIFY_TOKEN")
            .map_err(|_| "META_WEBHOOK_VERIFY_TOKEN is not set".to_owned())?;
        Ok(Self { verify_token })
    }
}
