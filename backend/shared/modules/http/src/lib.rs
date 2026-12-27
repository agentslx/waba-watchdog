//! The shared outbound HTTP client: reqwest over rustls, one timeout, our
//! user agent, and no redirects (a redirect is returned as the response, so
//! a customer webhook URL or an OIDC endpoint can never bounce a request to
//! another host).
//!
//! Build one per Lambda in the composition root (`Infra`) and clone it into
//! every datasource / module impl; clones share the connection pool. Need a
//! shorter limit for one call? Use `RequestBuilder::timeout` on that request.

use std::time::Duration;

pub use reqwest::Client;

/// Per-request timeout used in production.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// The client. `timeout` covers a whole request; connecting gets at most 5 s.
pub fn client(timeout: Duration) -> Client {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout.min(Duration::from_secs(5)))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("saas-template/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("static reqwest config is valid")
}
