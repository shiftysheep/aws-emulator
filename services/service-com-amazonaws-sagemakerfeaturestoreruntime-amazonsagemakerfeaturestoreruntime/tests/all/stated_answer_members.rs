// SPDX-License-Identifier: CC0-1.0

//! WHICH members an answer of this data plane carries on the wire.
//!
//! The rule under test: a success document states the body members its output shape declares —
//! every one of them — and a member the read has no value for is STATED with nothing (JSON
//! `null`) rather than left out of the document. `GetRecord`'s documented empty result ("If no
//! Record with RecordIdentifierValue is found, then an empty result is returned") is therefore
//! its output shape with `Record` and `ExpiresAt` both named and carrying nothing, not an
//! object naming neither: an SDK reports "no record" for a key whose value is `null` and
//! substitutes nothing at all for a key the document does not carry.
//!
//! The rows differ along what the rule generalises over — which read answers, which of its
//! members the read had a value for (none, one, all), and how many members the output shape
//! declares — and the recorded wire case (a `GetRecord` for an identifier a refused write never
//! stored) is one row.
//!
//! Every case goes through the real front door: the multi-service router, the restJson1
//! protocol and the model's own serializer, so what is asserted is the document a client reads.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group every row reads, and the two feature names its definition fixes.
const GROUP: &str = "customers";
const IDENTIFIER_FEATURE: &str = "customer_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// An event time well in the future, so no stored record's expiry is due while it is read.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";

/// A booted emulator holding this service only, with the feature group created.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Every operation of this data plane resolves its `FeatureGroupName` against the
        // feature groups the SageMaker CONTROL plane holds, so the group is registered in the
        // one shared directory exactly as `CreateFeatureGroup` registers it.
        engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: GROUP.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:123456789012:feature-group/{GROUP}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: Vec::new(),
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
        Self { router }
    }

    /// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
    /// body).
    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        // The SigV4 credential scope is how the router picks the claiming service: the 4th
        // field is this service's signing name.
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .body(
                body.map(|value| bytes::Bytes::from(value.to_string()))
                    .unwrap_or_default(),
            )
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// Write one record, so a read has something to serve.
    async fn put_record(&self, identifier: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/FeatureGroup/{GROUP}"),
                Some(json!({
                    "Record": [
                        { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": identifier },
                        { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": EVENT_TIME },
                    ]
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "writing {identifier} must answer 200, got {status} with {body}"
        );
    }
}

/// One row: the request to send and the members its answer must NAME, whatever value each
/// carries.
struct Case {
    what: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The members the answer's document must name, which is every body member the output
    /// shape declares.
    named: &'static [&'static str],
    /// The members that must be named and carry NOTHING.
    unset: &'static [&'static str],
}

/// RULE: every body member of an answer's output shape is named, and one the read has no value
/// for is named carrying nothing.
#[tokio::test]
async fn an_answer_names_every_body_member_of_its_output_shape() {
    let emulator = Emulator::new();
    emulator.put_record("C1").await;

    let cases = vec![
        Case {
            what: "GetRecord for an identifier that was never written (the recorded case)",
            method: "GET",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=absent\
                 &ExpirationTimeResponse=Enabled"
            ),
            body: None,
            named: &["ExpiresAt", "Record"],
            unset: &["ExpiresAt", "Record"],
        },
        Case {
            what: "GetRecord for a stored record under no TTL, so it has an expiry of none",
            method: "GET",
            uri: format!("/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1"),
            body: None,
            named: &["ExpiresAt", "Record"],
            unset: &["ExpiresAt"],
        },
        Case {
            what: "GetRecord projecting a feature the record does not carry",
            method: "GET",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName=nosuch"
            ),
            body: None,
            named: &["ExpiresAt", "Record"],
            unset: &["ExpiresAt", "Record"],
        },
        Case {
            what: "ListRecords whose page is the last one, so there is no token to resume from",
            method: "POST",
            uri: format!("/FeatureGroup/{GROUP}/ListRecords"),
            body: Some(json!({})),
            named: &["NextToken", "RecordIdentifiers"],
            unset: &["NextToken"],
        },
        Case {
            what: "BatchGetRecord for an identifier that was never written",
            method: "POST",
            uri: "/BatchGetRecord".to_string(),
            body: Some(json!({
                "Identifiers": [
                    {
                        "FeatureGroupName": GROUP,
                        "RecordIdentifiersValueAsString": ["absent"],
                    }
                ]
            })),
            named: &["Errors", "Records", "UnprocessedIdentifiers"],
            unset: &[],
        },
    ];

    for case in cases {
        let Case {
            what,
            method,
            uri,
            body,
            named,
            unset,
        } = case;
        let (status, document) = emulator.send(method, &uri, body).await;
        assert_eq!(
            status, 200,
            "case {what:?}: expected HTTP 200, got {status} with {document}"
        );
        let object = document
            .as_object()
            .unwrap_or_else(|| panic!("case {what:?}: expected a JSON object, got {document}"));
        for member in named {
            assert!(
                object.contains_key(*member),
                "case {what:?}: expected the answer to name {member}, got {document}"
            );
        }
        for member in unset {
            assert_eq!(
                object.get(*member),
                Some(&Value::Null),
                "case {what:?}: expected {member} named carrying nothing, got {document}"
            );
        }
        assert_eq!(
            object.len(),
            named.len(),
            "case {what:?}: expected exactly the members {named:?}, got {document}"
        );
    }
}

/// RULE: the value a read DID serve is the one the framework's codec rendered — stating the
/// members the read had no value for changes nothing else about the document.
#[tokio::test]
async fn a_served_value_is_the_one_the_codec_rendered() {
    let emulator = Emulator::new();
    emulator.put_record("C1").await;

    let (status, document) = emulator
        .send(
            "GET",
            &format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1\
                 &ExpirationTimeResponse=Enabled"
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected GetRecord 200, got {status} with {document}"
    );
    let served: Vec<(String, String)> = document["Record"]
        .as_array()
        .unwrap_or_else(|| panic!("expected the record to be served, got {document}"))
        .iter()
        .map(|feature| {
            (
                feature["FeatureName"].as_str().unwrap_or_default().to_owned(),
                feature["ValueAsString"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            )
        })
        .collect();
    assert_eq!(
        served,
        vec![
            (IDENTIFIER_FEATURE.to_string(), "C1".to_string()),
            (EVENT_TIME_FEATURE.to_string(), EVENT_TIME.to_string()),
        ],
        "expected the written record, got {document}"
    );
}

/// RULE: a FAILURE keeps the body this service's refusal path wrote — the statement above is
/// made over a SUCCESS document alone, so no error body gains a member of the output shape.
#[tokio::test]
async fn a_refusal_keeps_its_own_body() {
    let emulator = Emulator::new();

    let (status, document) = emulator
        .send(
            "GET",
            "/FeatureGroup/not%20a%20valid%20name!!?RecordIdentifierValueAsString=C1",
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "expected the refusal of a malformed name, got {status} with {document}"
    );
    let object = document
        .as_object()
        .unwrap_or_else(|| panic!("expected a JSON object, got {document}"));
    assert!(
        object.contains_key("message") && !object.contains_key("Record"),
        "expected the refusal's own body, got {document}"
    );
}
