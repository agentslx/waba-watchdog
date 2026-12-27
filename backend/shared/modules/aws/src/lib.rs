//! The AWS SDK config, loaded once per process and shared by every AWS-backed
//! impl (`infra-db` DynamoDB, `infra-secrets` SSM, `infra-event-bus` SNS,
//! `infra-notifier` SES). One cold start resolves region and credentials
//! once, and every AWS call has the same explicit bounds:
//!
//! - [`CONNECT_TIMEOUT`] per connection, [`ATTEMPT_TIMEOUT`] per attempt,
//!   [`OPERATION_TIMEOUT`] per call (all retries included);
//! - standard retry mode, [`MAX_ATTEMPTS`] attempts.
//!
//! Region, credentials and endpoints come from the default chain (env, the
//! Lambda role), so `AWS_ENDPOINT_URL_*` still works for local endpoints.

use std::time::Duration;

use aws_config::retry::RetryConfig;
use aws_config::timeout::TimeoutConfig;
use aws_config::{BehaviorVersion, SdkConfig};
use tokio::sync::OnceCell;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
pub const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);
pub const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_ATTEMPTS: u32 = 3;

/// The shared timeout settings (also for clients built by hand, e.g. tests).
pub fn timeouts() -> TimeoutConfig {
    TimeoutConfig::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .operation_attempt_timeout(ATTEMPT_TIMEOUT)
        .operation_timeout(OPERATION_TIMEOUT)
        .build()
}

/// The shared retry settings.
pub fn retries() -> RetryConfig {
    RetryConfig::standard().with_max_attempts(MAX_ATTEMPTS)
}

/// The process-wide SDK config (loaded on first use, then cloned).
pub async fn sdk_config() -> SdkConfig {
    static CONFIG: OnceCell<SdkConfig> = OnceCell::const_new();
    CONFIG
        .get_or_init(|| async {
            aws_config::defaults(BehaviorVersion::latest())
                .timeout_config(timeouts())
                .retry_config(retries())
                .load()
                .await
        })
        .await
        .clone()
}
