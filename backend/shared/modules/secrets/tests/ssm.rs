//! Seam 3: the secrets contract against `SsmSecrets`, with the SSM client
//! pointed at a fake Parameter Store endpoint (wiremock, AWS JSON protocol).

use aws_sdk_ssm::config::{BehaviorVersion, Credentials, Region, retry::RetryConfig};
use infra_secrets::ssm::SsmSecrets;
use infra_secrets::{Error, Secrets};
use wiremock::matchers::{body_partial_json, header, method};
use wiremock::{Mock, MockBuilder, MockServer, ResponseTemplate};

const PREFIX: &str = "/saas-template/test";

fn client(server: &MockServer) -> aws_sdk_ssm::Client {
    let config = aws_sdk_ssm::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new("us-east-1"))
        .credentials_provider(Credentials::new("test", "test", None, None, "static"))
        .endpoint_url(server.uri())
        .retry_config(RetryConfig::disabled())
        .build();
    aws_sdk_ssm::Client::from_conf(config)
}

fn get_parameter(name: &str) -> MockBuilder {
    Mock::given(method("POST"))
        .and(header("x-amz-target", "AmazonSSM.GetParameter"))
        .and(body_partial_json(
            serde_json::json!({ "Name": name, "WithDecryption": true }),
        ))
}

fn value(name: &str, value: &str) -> ResponseTemplate {
    ResponseTemplate::new(200)
        .insert_header("content-type", "application/x-amz-json-1.1")
        .set_body_json(serde_json::json!({
            "Parameter": { "Name": name, "Type": "SecureString", "Value": value, "Version": 1 }
        }))
}

fn not_found() -> ResponseTemplate {
    ResponseTemplate::new(400)
        .insert_header("content-type", "application/x-amz-json-1.1")
        .set_body_json(serde_json::json!({ "__type": "ParameterNotFound", "message": "" }))
}

/// A Parameter Store holding only `<PREFIX>/cipher_master_keys`.
async fn store() -> MockServer {
    let server = MockServer::start().await;
    let name = format!("{PREFIX}/cipher_master_keys");
    get_parameter(&name)
        .respond_with(value(&name, "1:fake-key"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(not_found())
        .with_priority(10)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn ssm_impl_meets_the_contract() {
    let server = store().await;
    let secrets = SsmSecrets::from_client(client(&server), PREFIX);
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
async fn trailing_slash_of_the_prefix_is_ignored() {
    let server = store().await;
    let secrets = SsmSecrets::from_client(client(&server), format!("{PREFIX}/"));
    assert_eq!(
        secrets.get("cipher_master_keys").await.unwrap(),
        "1:fake-key"
    );
}

#[tokio::test]
async fn a_value_is_read_once_then_cached() {
    let server = MockServer::start().await;
    let name = format!("{PREFIX}/auth_code_key");
    get_parameter(&name)
        .respond_with(value(&name, "k"))
        .expect(1)
        .mount(&server)
        .await;
    let secrets = SsmSecrets::from_client(client(&server), PREFIX);
    for _ in 0..3 {
        assert_eq!(secrets.get("auth_code_key").await.unwrap(), "k");
    }
}

#[tokio::test]
async fn an_empty_value_counts_as_missing() {
    let server = MockServer::start().await;
    let name = format!("{PREFIX}/paddle_api_key");
    get_parameter(&name)
        .respond_with(value(&name, ""))
        .mount(&server)
        .await;
    let secrets = SsmSecrets::from_client(client(&server), PREFIX);
    assert_eq!(
        secrets.get("paddle_api_key").await,
        Err(Error::NotFound("paddle_api_key".to_owned()))
    );
}

#[tokio::test]
async fn a_store_outage_is_a_backend_error_without_the_value() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(500)
                .insert_header("content-type", "application/x-amz-json-1.1")
                .set_body_json(
                    serde_json::json!({ "__type": "InternalServerError", "message": "boom" }),
                ),
        )
        .mount(&server)
        .await;
    let secrets = SsmSecrets::from_client(client(&server), PREFIX);
    assert!(matches!(
        secrets.get("cipher_master_keys").await,
        Err(Error::Backend(_))
    ));
}
