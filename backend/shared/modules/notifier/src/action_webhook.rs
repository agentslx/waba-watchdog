//! Action Webhook: POSTs a JSON body the feature built and signed to a
//! customer's own HTTPS endpoint (n8n, Make, their backend).
//!
//! SSRF guard, in layers: [`crate::check_webhook_url`] (https, public host,
//! port 443 or >= 1024, no user info) before saving and before every send;
//! give it [`infra_http::public_client`] so host names that resolve to a
//! non-public address fail at connect time; redirects are never followed
//! (a 3xx answer fails the delivery). Limits: request body
//! [`MAX_BODY_BYTES`], response read up to 4 KiB, the client's timeout.
//! 2xx = delivered; 408 / 429 / 5xx and network errors retry; other
//! answers fail permanently.

use async_trait::async_trait;
use reqwest::Client;
use reqwest::header::{CONTENT_TYPE, HeaderName, HeaderValue};

use crate::{ChannelKind, DeliveryError, Destination, Notification, Notifier, http};

/// Largest body we send.
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// How much of the answer we read (for the failure reason).
const MAX_RESPONSE_BYTES: usize = 4 * 1024;

pub struct ActionWebhook {
    client: Client,
    urls: http::UrlPolicy,
}

impl ActionWebhook {
    /// `client`: [`infra_http::public_client`] in production.
    pub fn new(client: Client) -> Self {
        Self {
            client,
            urls: http::UrlPolicy::Checked,
        }
    }

    /// Tests and local tools only: post to any URL (e.g. a fake server on
    /// 127.0.0.1). Ignored with `APP_ENV=prod` and on Lambda.
    pub fn with_unchecked_urls(mut self) -> Self {
        self.urls = http::UrlPolicy::Unchecked;
        self
    }
}

#[async_trait]
impl Notifier for ActionWebhook {
    async fn send(&self, to: &Destination, _n: &Notification) -> Result<(), DeliveryError> {
        let Destination::ActionWebhook { url, body, headers } = to else {
            return Err(DeliveryError::wrong_destination(
                ChannelKind::ActionWebhook,
                to,
            ));
        };
        self.urls.check(ChannelKind::ActionWebhook, url.expose())?;
        if body.len() > MAX_BODY_BYTES {
            return Err(DeliveryError::permanent("payload too large"));
        }
        let mut request = self
            .client
            .post(url.expose())
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        for (name, value) in headers {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| DeliveryError::permanent("invalid header name"))?;
            let value = HeaderValue::from_str(value)
                .map_err(|_| DeliveryError::permanent("invalid header value"))?;
            request = request.header(name, value);
        }
        let mut response = request
            .body(body.clone())
            .send()
            .await
            .map_err(http::transport_error)?;
        let status = response.status();
        let headers = response.headers().clone();
        let mut read = Vec::new();
        while read.len() < MAX_RESPONSE_BYTES {
            match response.chunk().await {
                Ok(Some(chunk)) => read.extend_from_slice(&chunk),
                _ => break,
            }
        }
        read.truncate(MAX_RESPONSE_BYTES);
        if status.is_success() {
            return Ok(());
        }
        Err(http::by_status(&http::Failure {
            status,
            headers,
            body: String::from_utf8_lossy(&read).into_owned(),
        }))
    }
}
