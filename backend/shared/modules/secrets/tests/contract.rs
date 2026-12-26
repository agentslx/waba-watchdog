//! Seam 3: secrets contract, run against every impl that works offline
//! (env, memory). The SSM impl is the same contract over Parameter Store;
//! it needs AWS and is checked manually (see `src/ssm.rs`).

use infra_secrets::{EnvSecrets, Error, MemorySecrets, Secrets};

async fn contract(secrets: &dyn Secrets) {
    assert_eq!(
        secrets.get("cipher_master_keys").await.unwrap(),
        "1:fake-key"
    );
    assert_eq!(
        secrets.get("missing_secret_xyz").await,
        Err(Error::NotFound("missing_secret_xyz".to_owned()))
    );
}

#[tokio::test]
async fn memory_impl() {
    contract(&MemorySecrets::new([("cipher_master_keys", "1:fake-key")])).await;
}

#[tokio::test]
async fn env_impl_reads_upper_snake_case_with_prefix() {
    // SAFETY: unique variable names, no other test reads or writes them.
    unsafe { std::env::set_var("SECRETS_TEST_CIPHER_MASTER_KEYS", "1:fake-key") };
    contract(&EnvSecrets::with_prefix("SECRETS_TEST_")).await;
}

#[tokio::test]
async fn env_impl_treats_empty_value_as_missing() {
    // SAFETY: unique variable name, no other test reads or writes it.
    unsafe { std::env::set_var("SECRETS_EMPTY_TEST_APP", "") };
    assert_eq!(
        EnvSecrets::with_prefix("SECRETS_EMPTY_TEST_")
            .get("app")
            .await,
        Err(Error::NotFound("app".to_owned()))
    );
}
