//! `DbConfig::from_vars`: the env rules every feature shares.

use std::collections::HashMap;

use infra_db::{DEFAULT_TABLE, DbConfig};

fn config(vars: &[(&str, &str)]) -> Result<DbConfig, String> {
    let vars: HashMap<String, String> = vars
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    DbConfig::from_vars(|name| vars.get(name).cloned())
}

#[test]
fn endpoint_selects_dynamodb_local_with_default_table() {
    assert_eq!(
        config(&[("DYNAMODB_ENDPOINT", "http://localhost:8000")]),
        Ok(DbConfig::DynamoDbLocal {
            endpoint: "http://localhost:8000".to_owned(),
            table: DEFAULT_TABLE.to_owned(),
        })
    );
    assert_eq!(
        config(&[
            ("DYNAMODB_ENDPOINT", "http://localhost:8000"),
            ("DYNAMODB_TABLE", "t")
        ]),
        Ok(DbConfig::DynamoDbLocal {
            endpoint: "http://localhost:8000".to_owned(),
            table: "t".to_owned(),
        })
    );
}

#[test]
fn table_alone_selects_aws() {
    assert_eq!(
        config(&[("DYNAMODB_TABLE", "t"), ("APP_ENV", "prod")]),
        Ok(DbConfig::DynamoDb {
            table: "t".to_owned()
        })
    );
}

#[test]
fn neither_is_memory_except_in_prod() {
    assert_eq!(config(&[]), Ok(DbConfig::Memory));
    assert_eq!(config(&[("DYNAMODB_TABLE", "")]), Ok(DbConfig::Memory));
    assert!(config(&[("APP_ENV", "prod")]).is_err());
    assert!(config(&[("APP_ENV", "production")]).is_err());
    assert!(config(&[("APP_ENV", " Prod ")]).is_err());
}

#[test]
fn neither_is_refused_on_lambda() {
    assert!(config(&[("AWS_EXECUTION_ENV", "AWS_Lambda_provided.al2023")]).is_err());
    assert!(config(&[("AWS_LAMBDA_RUNTIME_API", "127.0.0.1:9001")]).is_err());
}
