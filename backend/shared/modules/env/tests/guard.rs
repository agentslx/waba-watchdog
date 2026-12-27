//! One parse rule for "prod" and "on Lambda".

use std::collections::HashMap;

use infra_env::{deployed_in, is_prod_in, local_default_in, on_lambda_in};

fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name| map.get(name).cloned()
}

#[test]
fn prod_is_app_env_prod_or_production_in_any_case_and_spacing() {
    for v in ["prod", "production", "Prod", " PRODUCTION ", "prod\n"] {
        assert!(is_prod_in(vars(&[("APP_ENV", v)])), "{v:?}");
    }
    for v in ["", "dev", "staging", "preprod"] {
        assert!(!is_prod_in(vars(&[("APP_ENV", v)])), "{v:?}");
    }
    assert!(!is_prod_in(vars(&[])));
}

#[test]
fn lambda_is_detected_by_either_runtime_variable() {
    assert!(on_lambda_in(vars(&[(
        "AWS_LAMBDA_RUNTIME_API",
        "127.0.0.1:9001"
    )])));
    assert!(on_lambda_in(vars(&[(
        "AWS_EXECUTION_ENV",
        "AWS_Lambda_provided.al2023"
    )])));
    assert!(!on_lambda_in(vars(&[("AWS_EXECUTION_ENV", "")])));
    assert!(!on_lambda_in(vars(&[])));
}

#[test]
fn deployed_is_prod_or_lambda() {
    assert!(deployed_in(vars(&[("APP_ENV", "Prod")])));
    assert!(deployed_in(vars(&[("AWS_EXECUTION_ENV", "AWS_Lambda_x")])));
    assert!(!deployed_in(vars(&[("APP_ENV", "dev")])));
}

#[test]
fn local_defaults_are_refused_when_deployed() {
    let local = vars(&[]);
    assert_eq!(
        local_default_in(&local, "APP_URL", "http://localhost:3000"),
        Ok("http://localhost:3000".to_owned())
    );
    let lambda = vars(&[("AWS_EXECUTION_ENV", "AWS_Lambda_x"), ("APP_URL", " ")]);
    let err = local_default_in(&lambda, "APP_URL", "http://localhost:3000").unwrap_err();
    assert!(err.contains("APP_URL"), "{err}");
    let set = vars(&[("APP_ENV", "prod"), ("APP_URL", "https://app.example")]);
    assert_eq!(
        local_default_in(&set, "APP_URL", "http://localhost:3000"),
        Ok("https://app.example".to_owned())
    );
}
