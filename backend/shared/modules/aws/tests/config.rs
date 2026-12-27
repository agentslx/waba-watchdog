//! Every AWS call gets the same explicit bounds.

use infra_aws::{ATTEMPT_TIMEOUT, CONNECT_TIMEOUT, MAX_ATTEMPTS, OPERATION_TIMEOUT, sdk_config};

#[tokio::test]
async fn shared_config_has_timeouts_and_retries() {
    let c = sdk_config().await;
    let t = c.timeout_config().unwrap();
    assert_eq!(t.connect_timeout(), Some(CONNECT_TIMEOUT));
    assert_eq!(t.operation_attempt_timeout(), Some(ATTEMPT_TIMEOUT));
    assert_eq!(t.operation_timeout(), Some(OPERATION_TIMEOUT));
    assert_eq!(c.retry_config().unwrap().max_attempts(), MAX_ATTEMPTS);
}
