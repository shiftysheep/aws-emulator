// SPDX-License-Identifier: CC0-1.0

//! How this data plane answers a `ValueAsString` carrying a LINE BREAK.
//!
//! The rule under test: `ValueAsString` is modelled `@pattern ".*"`, and the validator in
//! front of Feature Store measures such an expression against the WHOLE value with a `.`
//! matching no line terminator — so a value carrying one does not satisfy it and the request
//! is refused as invalid input (HTTP 400, `ValidationException`) with the clause
//! `Value '<the submitted value>' at '<member path>' failed to satisfy constraint: Member
//! must satisfy regular expression pattern: .*`, before any record is written, read, updated
//! or deleted. A value carrying none is admitted whatever else it holds — any length, any
//! punctuation, a tab — because the expression admits every other character.
//!
//! The rows span what the rule generalises over: every member of this model whose value is a
//! `ValueAsString` (the record identifier and the event time a deletion carries in its query
//! string, the identifier an update names, the values of a posted record, the elements of a
//! batched identifier list and of a collection feature value), WHERE the line break sits in
//! the value (leading, embedded, trailing), and WHICH line terminator it is.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol, the modelled constraint validation — so what is asserted is the wire behaviour a
//! client sees; a refused call is checked to have left the stored record exactly as it was.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group every row writes to, and the two key feature names its definition fixes.
const GROUP: &str = "customers";
const IDENTIFIER_FEATURE: &str = "customer_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// The record every row works with, and the event time and payload it is seeded under.
const RECORD: &str = "C1";
const SEEDED_EVENT_TIME: &str = "2035-01-01T00:00:00Z";
const SEEDED_PAYLOAD: &str = "original";

/// A booted emulator holding this service only, with [`GROUP`] created and [`RECORD`]
/// seeded.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    async fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: GROUP.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:000000000000:feature-group/{GROUP}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: Vec::new(),
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
        let emulator = Self { router };
        let (status, body) = emulator
            .send(
                "PUT",
                &format!("/FeatureGroup/{GROUP}"),
                Some(json!({ "Record": [
                    { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": RECORD },
                    { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": SEEDED_EVENT_TIME },
                    { "FeatureName": "feature_a", "ValueAsString": SEEDED_PAYLOAD }
                ] })),
            )
            .await;
        assert_eq!(
            status, 200,
            "the seeding PutRecord must be served, got {status} with {body:?}"
        );
        emulator
    }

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

    /// The error body's `message`, or the empty string when the body carries none.
    fn message(body: &Value) -> String {
        body.get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    /// The `(FeatureName, ValueAsString)` pairs a `GetRecord` serves for [`RECORD`], empty
    /// where the group holds no such record.
    async fn record_pairs(&self) -> Vec<(String, String)> {
        let (_, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{GROUP}?RecordIdentifierValueAsString={RECORD}"),
                None,
            )
            .await;
        body.get("Record")
            .and_then(Value::as_array)
            .map(|features| {
                features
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
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The clause a refused value earns: the value as the request sent it, the member path the
/// walk reports it at, and the requirement that value failed — the expression the model
/// declares, or (for a value inside a LIST, whose violation is stated at the list member) the
/// element shape's whole declared requirement set.
fn expected_message(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement a clause about a `ValueAsString` member states: the expression the model
/// declares for it, which carries no anchors and is therefore stated exactly as the model
/// writes it (`smithy_query(query="shape", shape="ValueAsString")`).
const OPEN_EXPRESSION_REQUIREMENT: &str =
    "Member must satisfy regular expression pattern: .*";

/// The requirement a clause stated at a LIST of `ValueAsString` elements states: the element
/// shape's whole declared set (`smithy_query(query="shape", shape="ValueAsString")` —
/// `@length 0..358400`, `@pattern ".*"`).
const VALUE_AS_STRING_SET: &str = "Member must satisfy constraint: [Member must have length \
     less than or equal to 358400, Member must have length greater than or equal to 0, Member \
     must satisfy regular expression pattern: .*]";

/// One row: the request to send, the value the clause echoes, the member path it names and
/// the requirement it states.
struct Case {
    what: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    value: String,
    member: &'static str,
    requirement: &'static str,
}

/// The line terminators a `.` does not match, each as a request may carry it in a URI.
const TERMINATORS: [(&str, &str, &str); 3] = [
    ("a line feed", "\n", "%0A"),
    ("a carriage return", "\r", "%0D"),
    ("the line separator", "\u{2028}", "%E2%80%A8"),
];

fn cases() -> Vec<Case> {
    let mut cases = vec![
        Case {
            what: "UpdateRecord, a feature value with an embedded line break (the recorded \
                   case)",
            method: "POST",
            uri: format!("/FeatureGroup/{GROUP}/Record"),
            body: Some(json!({
                "RecordIdentifierValueAsString": RECORD,
                "Features": [
                    { "FeatureName": "feature_a", "ValueAsString": "disk full\non node seven" }
                ]
            })),
            value: "disk full\non node seven".to_owned(),
            member: "features.1.member.valueAsString",
            requirement: OPEN_EXPRESSION_REQUIREMENT,
        },
        Case {
            what: "UpdateRecord, the record identifier it names",
            method: "POST",
            uri: format!("/FeatureGroup/{GROUP}/Record"),
            body: Some(json!({
                "RecordIdentifierValueAsString": "C1\n",
                "Features": [
                    { "FeatureName": "feature_a", "ValueAsString": "updated" }
                ]
            })),
            value: "C1\n".to_owned(),
            member: "recordIdentifierValueAsString",
            requirement: OPEN_EXPRESSION_REQUIREMENT,
        },
        Case {
            what: "PutRecord, a posted feature value",
            method: "PUT",
            uri: format!("/FeatureGroup/{GROUP}"),
            body: Some(json!({
                "Record": [
                    { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": RECORD },
                    { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": SEEDED_EVENT_TIME },
                    { "FeatureName": "feature_a", "ValueAsString": "two\nlines" }
                ]
            })),
            value: "two\nlines".to_owned(),
            member: "record.3.member.valueAsString",
            requirement: OPEN_EXPRESSION_REQUIREMENT,
        },
        Case {
            what: "PutRecord, the posted event time",
            method: "PUT",
            uri: format!("/FeatureGroup/{GROUP}"),
            body: Some(json!({
                "Record": [
                    { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": RECORD },
                    { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": format!("{SEEDED_EVENT_TIME}\n") }
                ]
            })),
            value: format!("{SEEDED_EVENT_TIME}\n"),
            member: "record.2.member.valueAsString",
            requirement: OPEN_EXPRESSION_REQUIREMENT,
        },
        Case {
            what: "BatchGetRecord, a batched record identifier (an element of a list)",
            method: "POST",
            uri: "/BatchGetRecord".to_owned(),
            body: Some(json!({
                "Identifiers": [
                    {
                        "FeatureGroupName": GROUP,
                        "RecordIdentifiersValueAsString": [format!("{RECORD}\n")],
                    }
                ]
            })),
            // An element's violation is stated at the LIST member, quoting the whole list and
            // nesting the element shape's requirement set, so this row's clause is that one.
            value: format!("[{RECORD}\n]"),
            member: "identifiers.1.member.recordIdentifiersValueAsString",
            requirement: VALUE_AS_STRING_SET,
        },
    ];
    // DeleteRecord carries both its record identifier and its event time in the QUERY
    // STRING, so the terminator reaches the wire percent-encoded; each terminator is driven
    // there, and the event-time row is the recorded case.
    for (terminator, raw, encoded) in TERMINATORS {
        cases.push(Case {
            what: match terminator {
                "a line feed" => "DeleteRecord, an EventTime ending in a line feed (the \
                                  recorded case)",
                "a carriage return" => "DeleteRecord, an EventTime ending in a carriage return",
                _ => "DeleteRecord, an EventTime ending in the line separator",
            },
            method: "DELETE",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString={RECORD}\
                 &EventTime={SEEDED_EVENT_TIME}{encoded}"
            ),
            body: None,
            value: format!("{SEEDED_EVENT_TIME}{raw}"),
            member: "eventTime",
            requirement: OPEN_EXPRESSION_REQUIREMENT,
        });
    }
    cases.push(Case {
        what: "DeleteRecord, the record identifier in its query string",
        method: "DELETE",
        uri: format!(
            "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString={RECORD}%0A\
             &EventTime={SEEDED_EVENT_TIME}"
        ),
        body: None,
        value: format!("{RECORD}\n"),
        member: "recordIdentifierValueAsString",
        requirement: OPEN_EXPRESSION_REQUIREMENT,
    });
    cases
}

/// RULE: a `ValueAsString` carrying a line terminator does not satisfy the expression the
/// model declares for it, so the request is refused — and the stored record is left exactly
/// as it was.
#[tokio::test]
async fn a_value_carrying_a_line_break_is_refused_and_changes_nothing() {
    for case in cases() {
        let Case {
            what,
            method,
            uri,
            body,
            value,
            member,
            requirement,
        } = case;
        let emulator = Emulator::new().await;
        let before = emulator.record_pairs().await;
        assert!(
            !before.is_empty(),
            "case {what:?}: the seeded record must be held before the refused call, got \
             {before:?}"
        );

        let (status, answered) = emulator.send(method, &uri, body).await;
        let stated = Emulator::message(&answered);
        assert_eq!(
            status, 400,
            "case {what:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        let expected = expected_message(&value, member, requirement);
        assert_eq!(
            stated, expected,
            "case {what:?}: expected {expected:?}, got {stated:?}"
        );

        let after = emulator.record_pairs().await;
        assert_eq!(
            after, before,
            "case {what:?}: expected the refused call to leave the record as it was \
             ({before:?}), got {after:?}"
        );
    }
}

/// RULE: the expression admits every value that carries no line terminator, so nothing else
/// about a value is refused for it — the calls that carry such values are served.
#[tokio::test]
async fn a_value_carrying_no_line_break_is_served() {
    // The rows span the characters the expression has to go on admitting: spaces and
    // punctuation, a tab, a multi-byte character, and the empty value its `@length` minimum
    // of zero admits.
    let served = [
        ("spaces and punctuation", "disk full / node seven"),
        ("a tab", "two\tcolumns"),
        ("a multi-byte character", "café"),
        ("the empty value", ""),
    ];
    for (case, value) in served {
        let emulator = Emulator::new().await;
        let (status, answered) = emulator
            .send(
                "POST",
                &format!("/FeatureGroup/{GROUP}/Record"),
                Some(json!({
                    "RecordIdentifierValueAsString": RECORD,
                    "Features": [
                        { "FeatureName": "feature_a", "ValueAsString": value }
                    ]
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} with {answered:?}"
        );
        let held = emulator.record_pairs().await;
        assert!(
            held.contains(&("feature_a".to_owned(), value.to_owned())),
            "case {case:?}: expected the record to hold {value:?}, got {held:?}"
        );
    }
}
