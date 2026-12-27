//! Seam 3: one contract suite for the event bus, run against every impl.
//!
//! Each case is an `async fn(&dyn Probe)`. A probe owns a bus and reports
//! what actually left it: for `MemoryBus` the recorded events, for `SnsBus`
//! the `Publish` calls a fake SNS endpoint (wiremock) received, decoded the
//! way SNS hands them to subscribers (message body + message attributes).

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, Error, EventBus, MAX_MESSAGE_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// One delivered message as a subscriber sees it.
#[derive(Debug, Clone)]
pub struct Delivered {
    pub body: String,
    /// Attribute name -> (data type, value).
    pub attributes: BTreeMap<String, (String, String)>,
}

#[async_trait]
pub trait Probe: Send + Sync {
    fn bus(&self) -> Arc<dyn EventBus>;
    async fn delivered(&self) -> Vec<Delivered>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TemplateSeen {
    template_id: String,
    name: String,
}

fn template_seen() -> Envelope {
    Envelope::new(
        "observation.test_template_seen",
        2,
        1_782_460_800,
        &TemplateSeen {
            template_id: "1234567890123456789".into(),
            name: "order_confirmation".into(),
        },
    )
    .unwrap()
    .workspace("ws-1")
    .connection("conn-1")
}

mod cases {
    use super::*;

    pub async fn published_body_is_the_envelope_json(p: &dyn Probe) {
        let envelope = template_seen();
        p.bus().publish(&envelope).await.unwrap();

        let delivered = p.delivered().await;
        assert_eq!(delivered.len(), 1);
        let back = Envelope::from_json(&delivered[0].body).unwrap();
        assert_eq!(back, envelope);
        let payload: TemplateSeen = back.decode().unwrap();
        assert_eq!(payload.template_id, "1234567890123456789");
        let raw: serde_json::Value = serde_json::from_str(&delivered[0].body).unwrap();
        assert_eq!(raw["type"], "observation.test_template_seen");
        assert_eq!(raw["version"], 2);
        assert_eq!(raw["occurred_at"], 1_782_460_800);
        assert_eq!(raw["workspace_id"], "ws-1");
        assert_eq!(raw["connection_id"], "conn-1");
        assert_eq!(raw["payload"]["template_id"], "1234567890123456789");
    }

    pub async fn filter_attributes_carry_type_version_and_scope(p: &dyn Probe) {
        p.bus().publish(&template_seen()).await.unwrap();

        let attrs = &p.delivered().await[0].attributes;
        let attr = |name: &str| attrs.get(name).cloned();
        assert_eq!(
            attr("event_type"),
            Some(("String".into(), "observation.test_template_seen".into()))
        );
        assert_eq!(attr("event_version"), Some(("Number".into(), "2".into())));
        assert_eq!(attr("workspace_id"), Some(("String".into(), "ws-1".into())));
        assert_eq!(
            attr("connection_id"),
            Some(("String".into(), "conn-1".into()))
        );
        assert_eq!(attrs.len(), 4);
    }

    pub async fn unscoped_event_has_no_scope_attributes(p: &dyn Probe) {
        let envelope = Envelope::new("rate_card.updated", 1, 1, &json!({})).unwrap();
        p.bus().publish(&envelope).await.unwrap();

        let delivered = &p.delivered().await[0];
        assert!(!delivered.attributes.contains_key("workspace_id"));
        assert!(!delivered.attributes.contains_key("connection_id"));
        let raw: serde_json::Value = serde_json::from_str(&delivered.body).unwrap();
        assert!(raw.get("workspace_id").is_none());
        assert_eq!(Envelope::from_json(&delivered.body).unwrap(), envelope);
    }

    pub async fn events_are_delivered_in_publish_order(p: &dyn Probe) {
        for i in 0..3 {
            let e = Envelope::new("t", 1, i, &json!({ "i": i }))
                .unwrap()
                .with_id(format!("id-{i}"));
            p.bus().publish(&e).await.unwrap();
        }
        let ids: Vec<String> = p
            .delivered()
            .await
            .iter()
            .map(|d| Envelope::from_json(&d.body).unwrap().id)
            .collect();
        assert_eq!(ids, ["id-0", "id-1", "id-2"]);
    }

    pub async fn oversized_message_is_rejected_and_not_sent(p: &dyn Probe) {
        let big = "x".repeat(MAX_MESSAGE_BYTES);
        let envelope = Envelope::new("t", 1, 1, &json!({ "big": big })).unwrap();

        let err = p.bus().publish(&envelope).await.unwrap_err();

        assert!(matches!(err, Error::TooLarge(_)), "{err:?}");
        assert!(p.delivered().await.is_empty());
    }

    pub async fn message_attributes_count_against_the_limit(p: &dyn Probe) {
        // Body alone just fits; with its attributes (as SNS counts) it does not.
        let make = |big: &str| {
            Envelope::new("t", 1, 1, &json!({ "big": big }))
                .unwrap()
                .workspace("ws_1")
        };
        let overhead = make("").to_json().len();
        let envelope = make(&"x".repeat(MAX_MESSAGE_BYTES - overhead - 5));
        assert!(envelope.to_json().len() <= MAX_MESSAGE_BYTES);

        let err = p.bus().publish(&envelope).await.unwrap_err();

        assert!(matches!(err, Error::TooLarge(_)), "{err:?}");
        assert!(p.delivered().await.is_empty());
    }
}

/// Runs every case against a fresh probe from `$make` (an async expr).
macro_rules! contract {
    ($module:ident, $make:expr) => {
        mod $module {
            use super::*;
            contract!(@case $make, published_body_is_the_envelope_json);
            contract!(@case $make, filter_attributes_carry_type_version_and_scope);
            contract!(@case $make, unscoped_event_has_no_scope_attributes);
            contract!(@case $make, events_are_delivered_in_publish_order);
            contract!(@case $make, oversized_message_is_rejected_and_not_sent);
            contract!(@case $make, message_attributes_count_against_the_limit);
        }
    };
    (@case $make:expr, $case:ident) => {
        #[tokio::test]
        async fn $case() {
            let probe = $make;
            cases::$case(&probe).await;
        }
    };
}

mod memory_probe {
    use super::*;
    use infra_event_bus::MemoryBus;

    pub struct MemoryProbe(pub MemoryBus);

    #[async_trait]
    impl Probe for MemoryProbe {
        fn bus(&self) -> Arc<dyn EventBus> {
            Arc::new(self.0.clone())
        }
        async fn delivered(&self) -> Vec<Delivered> {
            self.0
                .published()
                .iter()
                .map(|e| Delivered {
                    body: e.to_json(),
                    attributes: e
                        .attributes()
                        .into_iter()
                        .map(|a| (a.name.to_owned(), (a.data_type.to_owned(), a.value)))
                        .collect(),
                })
                .collect()
        }
    }
}

contract!(
    memory,
    memory_probe::MemoryProbe(infra_event_bus::MemoryBus::new())
);

#[cfg(feature = "sns")]
mod sns_probe {
    use super::*;
    use aws_sdk_sns::config::retry::RetryConfig;
    use aws_sdk_sns::config::{BehaviorVersion, Credentials, Region};
    use infra_event_bus::sns::SnsBus;
    use wiremock::matchers::{body_string_contains, method};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    pub const TOPIC: &str = "arn:aws:sns:us-east-1:000000000000:waba-watchdog-events";

    pub struct SnsProbe {
        pub server: MockServer,
        pub bus: Arc<SnsBus>,
    }

    impl SnsProbe {
        pub async fn start() -> Self {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(body_string_contains("Action=Publish"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    "<PublishResponse xmlns=\"http://sns.amazonaws.com/doc/2010-03-31/\">\
                     <PublishResult><MessageId>m-1</MessageId></PublishResult>\
                     <ResponseMetadata><RequestId>r-1</RequestId></ResponseMetadata>\
                     </PublishResponse>",
                ))
                .mount(&server)
                .await;
            let config = aws_sdk_sns::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(Credentials::new("AKIDFAKE", "fake", None, None, "test"))
                .endpoint_url(server.uri())
                .retry_config(RetryConfig::disabled())
                .build();
            let bus = SnsBus::new(aws_sdk_sns::Client::from_conf(config), TOPIC);
            Self {
                server,
                bus: Arc::new(bus),
            }
        }
    }

    #[async_trait]
    impl Probe for SnsProbe {
        fn bus(&self) -> Arc<dyn EventBus> {
            self.bus.clone()
        }
        async fn delivered(&self) -> Vec<Delivered> {
            let requests = self.server.received_requests().await.unwrap_or_default();
            requests
                .iter()
                .map(|r| {
                    let form: BTreeMap<String, String> =
                        serde_urlencoded::from_bytes(&r.body).unwrap();
                    assert_eq!(form["TopicArn"], TOPIC);
                    let mut attributes = BTreeMap::new();
                    for n in 1.. {
                        let p = format!("MessageAttributes.entry.{n}");
                        let Some(name) = form.get(&format!("{p}.Name")) else {
                            break;
                        };
                        attributes.insert(
                            name.clone(),
                            (
                                form[&format!("{p}.Value.DataType")].clone(),
                                form[&format!("{p}.Value.StringValue")].clone(),
                            ),
                        );
                    }
                    Delivered {
                        body: form["Message"].clone(),
                        attributes,
                    }
                })
                .collect()
        }
    }
}

#[cfg(feature = "sns")]
contract!(sns, sns_probe::SnsProbe::start().await);

#[cfg(feature = "sns")]
#[tokio::test]
async fn sns_service_error_is_a_backend_error() {
    use wiremock::matchers::method;
    use wiremock::{Mock, ResponseTemplate};

    let probe = sns_probe::SnsProbe::start().await;
    probe.server.reset().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string(
            "<ErrorResponse><Error><Type>Receiver</Type><Code>InternalError</Code>\
             <Message>boom</Message></Error><RequestId>r</RequestId></ErrorResponse>",
        ))
        .mount(&probe.server)
        .await;

    let err = probe.bus().publish(&template_seen()).await.unwrap_err();

    assert!(matches!(err, Error::Backend(_)), "{err:?}");
}
