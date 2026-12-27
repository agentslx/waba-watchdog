//! `from_env` refuses env secrets when deployed. Own test binary (own
//! process), since it changes process env.

use infra_secrets::{Error, names};

#[tokio::test]
async fn env_secrets_are_refused_in_prod_without_ssm() {
    // SAFETY: the only test in this binary; nothing else reads env here.
    unsafe {
        std::env::remove_var("SSM_PREFIX");
        std::env::set_var("CIPHER_MASTER_KEYS", "1:fake-key");
        std::env::set_var("APP_ENV", "prod");
    }
    let secrets = infra_secrets::from_env().await;
    assert!(matches!(
        secrets.get(names::CIPHER_MASTER_KEYS).await,
        Err(Error::Backend(_))
    ));

    // SAFETY: as above.
    unsafe { std::env::set_var("APP_ENV", "dev") };
    let secrets = infra_secrets::from_env().await;
    assert_eq!(
        secrets.get(names::CIPHER_MASTER_KEYS).await.unwrap(),
        "1:fake-key"
    );
}
