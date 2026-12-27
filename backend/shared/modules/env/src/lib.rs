//! Where the process runs: the one "is prod / on Lambda" guard.
//!
//! Local dev shortcuts (in-memory db, env secrets, fake payments, dev CORS,
//! localhost defaults) are refused when [`deployed`] is true, so a missing
//! env value fails loudly at cold start instead of failing open.
//!
//! - prod: `APP_ENV` is `prod` or `production` (trimmed, any case).
//! - on Lambda: `AWS_LAMBDA_RUNTIME_API` or `AWS_EXECUTION_ENV` is set
//!   (both are set by the Lambda runtime).
//!
//! Each check has a `*_in` variant over any variable source, for tests.

/// `APP_ENV` says production.
pub fn is_prod() -> bool {
    is_prod_in(process_env)
}

/// Running inside the AWS Lambda runtime (or its local emulator).
pub fn on_lambda() -> bool {
    on_lambda_in(process_env)
}

/// Prod or on Lambda: local dev shortcuts are refused.
pub fn deployed() -> bool {
    deployed_in(process_env)
}

pub fn is_prod_in(var: impl Fn(&str) -> Option<String>) -> bool {
    var("APP_ENV").is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "prod" | "production"
        )
    })
}

pub fn on_lambda_in(var: impl Fn(&str) -> Option<String>) -> bool {
    ["AWS_LAMBDA_RUNTIME_API", "AWS_EXECUTION_ENV"]
        .iter()
        .any(|name| var(name).is_some_and(|v| !v.trim().is_empty()))
}

pub fn deployed_in(var: impl Fn(&str) -> Option<String>) -> bool {
    is_prod_in(&var) || on_lambda_in(&var)
}

/// Value of a variable that has a local default: required (error) when
/// [`deployed_in`], else `local_default` when unset or empty.
pub fn local_default_in(
    var: impl Fn(&str) -> Option<String>,
    name: &str,
    local_default: &str,
) -> Result<String, String> {
    match var(name).filter(|v| !v.trim().is_empty()) {
        Some(v) => Ok(v),
        None if deployed_in(&var) => Err(format!(
            "{name} is required with APP_ENV=prod and on Lambda (the local default is refused)"
        )),
        None => Ok(local_default.to_owned()),
    }
}

/// [`local_default_in`] over the process env.
pub fn local_default(name: &str, local_default: &str) -> Result<String, String> {
    local_default_in(process_env, name, local_default)
}

fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}
