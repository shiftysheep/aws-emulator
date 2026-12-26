// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the rule every write of this data plane holds the value posted
//! for the feature group's own EVENT-TIME feature to: it is held against the `FeatureType`
//! the group declared THAT feature with, like the value of every other feature of the group.
//!
//! "An `EventTime` can be a `String` or `Fractional`. `Fractional`: `EventTime` feature
//! values must be a Unix timestamp in seconds. `String`: `EventTime` feature values must be
//! an ISO-8601 string in the format. The following formats are supported
//! `yyyy-MM-dd'T'HH:mm:ssZ` and `yyyy-MM-dd'T'HH:mm:ss.SSSZ`"
//! (`smithy_query(query="doc", shape="CreateFeatureGroupRequest",
//! member="EventTimeFeatureName")`): the declared type picks exactly ONE of the two
//! spellings, so a group declaring that feature `Fractional` holds a number of seconds there
//! and nothing else, and one declaring it `String` an ISO-8601 timestamp and nothing else.
//!
//! What the rows span: the type the group declares its event-time feature with, the FORM of
//! the posted value (both documented ISO-8601 formats, whole and fractional seconds, a
//! negative instant, a value that is no timestamp at all), and the write that posts it — the
//! whole-record write, the partial update and one entry of the batched write. The
//! counterpart is asserted too: a group for which no `FeatureDefinitions` were recorded
//! declares no type for that feature, so either spelling is read there.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol and the modelled constraint validation — so what is asserted is the wire
//! behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{
    FeatureDefinitionRecord, FeatureGroupDirectory, FeatureGroupRecord,
};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// A feature group whose event-time feature is declared `String`.
const STRING_GROUP: &str = "orders";
const STRING_IDENTIFIER_FEATURE: &str = "sku";
const STRING_EVENT_TIME_FEATURE: &str = "placed";

/// A feature group whose event-time feature is declared `Fractional`, fixing two OTHER
/// feature names: no row below can be served by reading one group's schema for another.
const FRACTIONAL_GROUP: &str = "sightings";
const FRACTIONAL_IDENTIFIER_FEATURE: &str = "event_id";
const FRACTIONAL_EVENT_TIME_FEATURE: &str = "seen_at";

/// A `Fractional` feature of that group which is NOT its event-time feature, so the two can
/// be posted the same value and held to the same rule.
const WEIGHT_FEATURE: &str = "weight";

/// A feature group for which the control plane recorded NO `FeatureDefinitions`, so it
/// declares no type for its event-time feature.
const SCHEMALESS_GROUP: &str = "legacy";

/// The record identifier every case writes under.
const IDENTIFIER: &str = "U1";

/// The event time each group is SEEDED with, before the partial update under test moves it:
/// earlier than every accepted value below, so no accepted update is refused for being
/// older than the record it updates. Each is in the spelling its group's declared type
/// fixes.
const SEEDED_ISO: &str = "1970-01-01T00:00:00Z";
const SEEDED_SECS: &str = "-172800";

/// A booted emulator holding this service, with the three feature groups above created.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let emulator = Self { engine, router };
        emulator.create_feature_group(
            STRING_GROUP,
            STRING_IDENTIFIER_FEATURE,
            STRING_EVENT_TIME_FEATURE,
            vec![
                scalar(STRING_IDENTIFIER_FEATURE, "String"),
                scalar(STRING_EVENT_TIME_FEATURE, "String"),
                scalar("ratio", "Fractional"),
                scalar("label", "String"),
            ],
        );
        emulator.create_feature_group(
            FRACTIONAL_GROUP,
            FRACTIONAL_IDENTIFIER_FEATURE,
            FRACTIONAL_EVENT_TIME_FEATURE,
            vec![
                scalar(FRACTIONAL_IDENTIFIER_FEATURE, "String"),
                scalar(FRACTIONAL_EVENT_TIME_FEATURE, "Fractional"),
                scalar(WEIGHT_FEATURE, "Fractional"),
            ],
        );
        emulator.create_feature_group(
            SCHEMALESS_GROUP,
            STRING_IDENTIFIER_FEATURE,
            STRING_EVENT_TIME_FEATURE,
            Vec::new(),
        );
        emulator
    }

    /// Create a feature group the way the SageMaker control plane's `CreateFeatureGroup`
    /// does: by registering its definition — the two feature names it fixes and the
    /// `FeatureDefinitions` it was created with — in the ONE shared feature-group directory
    /// this data plane resolves names against.
    fn create_feature_group(
        &self,
        name: &str,
        identifier_feature: &str,
        event_time_feature: &str,
        feature_definitions: Vec<FeatureDefinitionRecord>,
    ) {
        self.engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: name.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:123456789012:feature-group/{name}"),
                record_identifier_feature_name: identifier_feature.to_owned(),
                event_time_feature_name: event_time_feature.to_owned(),
                feature_definitions,
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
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

    /// The whole-record write: `PutRecord` of `record` into `group`.
    async fn put_record(&self, group: &str, record: &Value) -> (u16, Value) {
        self.send(
            "PUT",
            &format!("/FeatureGroup/{group}"),
            Some(json!({ "Record": record })),
        )
        .await
    }

    /// The PARTIAL write: `UpdateRecord` of the record [`IDENTIFIER`] of `group`.
    async fn update_record(&self, group: &str, features: &Value) -> (u16, Value) {
        self.send(
            "POST",
            &format!("/FeatureGroup/{group}/Record"),
            Some(json!({
                "RecordIdentifierValueAsString": IDENTIFIER,
                "Features": features
            })),
        )
        .await
    }

    /// The bulk write: one `BatchWriteRecord` entry carrying `record`.
    async fn batch_write_record(&self, group: &str, record: &Value) -> (u16, Value) {
        self.send(
            "POST",
            "/BatchWriteRecord",
            Some(json!({ "Entries": [{ "FeatureGroupName": group, "Record": record }] })),
        )
        .await
    }

    /// The value `GetRecord` serves for the feature `name` of the record [`IDENTIFIER`] of
    /// `group`, and [`Value::Null`] for a record the store does not hold or a feature it
    /// holds no value for.
    async fn served_value(&self, group: &str, name: &str) -> Value {
        let (status, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{group}?RecordIdentifierValueAsString={IDENTIFIER}"),
                None,
            )
            .await;
        if status != 200 {
            return Value::Null;
        }
        body.get("Record")
            .and_then(Value::as_array)
            .and_then(|record| {
                record
                    .iter()
                    .find(|held| held["FeatureName"].as_str() == Some(name))
                    .and_then(|held| held.get("ValueAsString").cloned())
            })
            .unwrap_or(Value::Null)
    }

    /// Seed the record the partial update under test moves, with the event time its group's
    /// declared type spells.
    async fn seed(&self, group: &str) {
        let (status, body) = self.put_record(group, &whole_record(group, seeded(group))).await;
        assert_eq!(
            status, 200,
            "seeding {group}: expected the record to be stored, got {status} with body {body:?}"
        );
    }
}

/// One `FeatureDefinition` of a group's schema holding ONE value of `feature_type`.
fn scalar(name: &str, feature_type: &str) -> FeatureDefinitionRecord {
    FeatureDefinitionRecord {
        feature_name: name.to_owned(),
        feature_type: feature_type.to_owned(),
        collection_type: None,
    }
}

/// One `FeatureValue` whose value is in `ValueAsString`.
fn feature(name: &str, value: &str) -> Value {
    json!({ "FeatureName": name, "ValueAsString": value })
}

/// The name of the feature `group`'s definition fixes as its event-time feature.
fn event_time_feature(group: &str) -> &'static str {
    if group == FRACTIONAL_GROUP {
        FRACTIONAL_EVENT_TIME_FEATURE
    } else {
        STRING_EVENT_TIME_FEATURE
    }
}

/// The event time `group` is seeded with, in the spelling its declared type fixes.
fn seeded(group: &str) -> &'static str {
    if group == FRACTIONAL_GROUP {
        SEEDED_SECS
    } else {
        SEEDED_ISO
    }
}

/// A whole record of `group` stating `event_time` for its event-time feature.
fn whole_record(group: &str, event_time: &str) -> Value {
    if group == FRACTIONAL_GROUP {
        json!([
            feature(FRACTIONAL_IDENTIFIER_FEATURE, IDENTIFIER),
            feature(FRACTIONAL_EVENT_TIME_FEATURE, event_time),
            feature(WEIGHT_FEATURE, "70.5")
        ])
    } else {
        json!([
            feature(STRING_IDENTIFIER_FEATURE, IDENTIFIER),
            feature(STRING_EVENT_TIME_FEATURE, event_time),
            feature("label", "gold")
        ])
    }
}

/// The wire error code of an error response: restJson1 carries it as the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The message an error response carries.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The `(ErrorCode, ErrorMessage)` pairs a `BatchWriteRecord` response reports.
fn reported_errors(body: &Value) -> Vec<(String, String)> {
    body.get("Errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .map(|error| {
                    (
                        error["ErrorCode"].as_str().unwrap_or_default().to_owned(),
                        error["ErrorMessage"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What a value posted for a `String`-declared event-time feature earns when it is no
/// ISO-8601 timestamp: the event-time rule states the spelling that feature's declared type
/// requires.
fn not_iso8601(feature_name: &str, value: &str) -> String {
    format!(
        "EventTime: the event time feature '{feature_name}' must carry an ISO-8601 timestamp, \
         not '{value}'"
    )
}

/// What a value posted for a `Fractional` feature earns when the type cannot hold it — the
/// refusal EVERY `Fractional` feature of a group earns for such a value, the group's own
/// event-time feature included.
fn unparseable_fractional(feature_name: &str) -> String {
    format!(
        "Validation Error: Attempted to parse the feature value for the feature named \
         [{feature_name}] into a FeatureValue of type Fractional. The provided value must be \
         within the range of a 64 bit floating point number."
    )
}

/// What a write of one row is expected to answer.
enum Expected {
    /// Stored, and served back with the value exactly as it was posted.
    Accepted,
    /// Refused with the modelled `ValidationError` stating this message, the store
    /// unchanged.
    Refused(String),
}

/// One row: the case, the group written to, the event time posted for that group's
/// event-time feature, and what the write answers.
struct Row {
    case: &'static str,
    group: &'static str,
    event_time: &'static str,
    expected: Expected,
}

/// The class the rule spans: each declared type against each FORM a posted value takes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // "String: EventTime feature values must be an ISO-8601 string … yyyy-MM-dd'T'HH:mm:ssZ"
            case: "a String event-time feature in the seconds ISO-8601 format",
            group: STRING_GROUP,
            event_time: "2035-01-01T00:00:00Z",
            expected: Expected::Accepted,
        },
        Row {
            // …"and yyyy-MM-dd'T'HH:mm:ss.SSSZ", the second documented format.
            case: "a String event-time feature in the milliseconds ISO-8601 format",
            group: STRING_GROUP,
            event_time: "2035-01-01T00:00:00.500Z",
            expected: Expected::Accepted,
        },
        Row {
            // The spelling the documentation reserves for a `Fractional` event-time
            // feature is no value of a `String`-declared one.
            case: "a String event-time feature in whole epoch seconds",
            group: STRING_GROUP,
            event_time: "2051222400",
            expected: Expected::Refused(not_iso8601(STRING_EVENT_TIME_FEATURE, "2051222400")),
        },
        Row {
            case: "a String event-time feature in fractional epoch seconds",
            group: STRING_GROUP,
            event_time: "2051222400.5",
            expected: Expected::Refused(not_iso8601(STRING_EVENT_TIME_FEATURE, "2051222400.5")),
        },
        Row {
            case: "a String event-time feature in negative epoch seconds",
            group: STRING_GROUP,
            event_time: "-86400",
            expected: Expected::Refused(not_iso8601(STRING_EVENT_TIME_FEATURE, "-86400")),
        },
        Row {
            case: "a String event-time feature carrying no timestamp at all",
            group: STRING_GROUP,
            event_time: "whenever",
            expected: Expected::Refused(not_iso8601(STRING_EVENT_TIME_FEATURE, "whenever")),
        },
        Row {
            // "Fractional: EventTime feature values must be a Unix timestamp in seconds."
            case: "a Fractional event-time feature in whole epoch seconds",
            group: FRACTIONAL_GROUP,
            event_time: "2051222400",
            expected: Expected::Accepted,
        },
        Row {
            case: "a Fractional event-time feature in fractional epoch seconds",
            group: FRACTIONAL_GROUP,
            event_time: "2051222400.5",
            expected: Expected::Accepted,
        },
        Row {
            // An instant before the epoch is still a number of seconds, and so a value of
            // the declared type.
            case: "a Fractional event-time feature in negative epoch seconds",
            group: FRACTIONAL_GROUP,
            event_time: "-86400",
            expected: Expected::Accepted,
        },
        Row {
            case: "a Fractional event-time feature as a seconds ISO-8601 string",
            group: FRACTIONAL_GROUP,
            event_time: "2035-01-01T00:00:00Z",
            expected: Expected::Refused(unparseable_fractional(FRACTIONAL_EVENT_TIME_FEATURE)),
        },
        Row {
            case: "a Fractional event-time feature as a milliseconds ISO-8601 string",
            group: FRACTIONAL_GROUP,
            event_time: "2035-01-01T00:00:00.500Z",
            expected: Expected::Refused(unparseable_fractional(FRACTIONAL_EVENT_TIME_FEATURE)),
        },
        Row {
            case: "a Fractional event-time feature carrying no number at all",
            group: FRACTIONAL_GROUP,
            event_time: "whenever",
            expected: Expected::Refused(unparseable_fractional(FRACTIONAL_EVENT_TIME_FEATURE)),
        },
        Row {
            // The counterpart: no `FeatureDefinitions` were recorded for this group, so
            // there is no declared type to hold the value against and either spelling of an
            // event time is read.
            case: "a group with no recorded schema, in ISO-8601",
            group: SCHEMALESS_GROUP,
            event_time: "2035-01-01T00:00:00Z",
            expected: Expected::Accepted,
        },
        Row {
            case: "a group with no recorded schema, in epoch seconds",
            group: SCHEMALESS_GROUP,
            event_time: "2051222400",
            expected: Expected::Accepted,
        },
    ]
}

#[tokio::test]
async fn the_whole_record_write_holds_the_event_time_against_its_declared_feature_type() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        let record = whole_record(row.group, row.event_time);
        let (status, body) = emulator.put_record(row.group, &record).await;
        let served = emulator
            .served_value(row.group, event_time_feature(row.group))
            .await;
        match &row.expected {
            Expected::Accepted => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected PutRecord to store the record, got {status} with \
                     body {body:?}"
                );
                assert_eq!(
                    served,
                    json!(row.event_time),
                    "case {case:?}: expected GetRecord to serve the posted event time, got \
                     {served:?}"
                );
            }
            Expected::Refused(message) => {
                let code = error_code(&body);
                let text = error_message(&body);
                assert_eq!(
                    (status, code.as_str(), text.as_str()),
                    (400, "ValidationError", message.as_str()),
                    "case {case:?}: expected HTTP 400 ValidationError stating the rule, got \
                     {status} {code:?} with message {text:?}"
                );
                assert_eq!(
                    served,
                    Value::Null,
                    "case {case:?}: expected the refused write to store no record, got \
                     {served:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_partial_update_holds_the_event_time_against_its_declared_feature_type() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        emulator.seed(row.group).await;
        let event_time_feature_name = event_time_feature(row.group);
        let (status, body) = emulator
            .update_record(
                row.group,
                &json!([feature(event_time_feature_name, row.event_time)]),
            )
            .await;
        let served = emulator
            .served_value(row.group, event_time_feature_name)
            .await;
        match &row.expected {
            Expected::Accepted => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected UpdateRecord to apply the update, got {status} \
                     with body {body:?}"
                );
                assert_eq!(
                    served,
                    json!(row.event_time),
                    "case {case:?}: expected GetRecord to serve the posted event time, got \
                     {served:?}"
                );
            }
            Expected::Refused(message) => {
                let code = error_code(&body);
                let text = error_message(&body);
                assert_eq!(
                    (status, code.as_str(), text.as_str()),
                    (400, "ValidationError", message.as_str()),
                    "case {case:?}: expected HTTP 400 ValidationError stating the rule, got \
                     {status} {code:?} with message {text:?}"
                );
                assert_eq!(
                    served,
                    json!(seeded(row.group)),
                    "case {case:?}: expected the refused update to leave the record's event \
                     time unchanged, got {served:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_batched_write_holds_the_event_time_against_its_declared_feature_type() {
    // One entry per call, each reported the way that defect is reported: a value no declared
    // `FeatureType` can hold is a malformed value in the REQUEST, so the whole call is
    // refused and nothing is written, while an event time the declared type does hold but
    // which states no instant is that ENTRY's own failure, reported in `Errors`.
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        let record = whole_record(row.group, row.event_time);
        let (status, body) = emulator.batch_write_record(row.group, &record).await;
        let errors = reported_errors(&body);
        let served = emulator
            .served_value(row.group, event_time_feature(row.group))
            .await;
        match &row.expected {
            Expected::Accepted => {
                assert_eq!(
                    (status, errors.clone()),
                    (200, Vec::new()),
                    "case {case:?}: expected the entry to be written with no failure \
                     reported, got {status} with body {body:?}"
                );
                assert_eq!(
                    served,
                    json!(row.event_time),
                    "case {case:?}: expected GetRecord to serve the posted event time, got \
                     {served:?}"
                );
            }
            Expected::Refused(message) => {
                if status == 400 {
                    let code = error_code(&body);
                    let text = error_message(&body);
                    assert_eq!(
                        (code.as_str(), text.as_str()),
                        ("ValidationError", message.as_str()),
                        "case {case:?}: expected the whole call refused with the rule, got \
                         {code:?} with message {text:?}"
                    );
                } else {
                    assert_eq!(
                        (status, errors.clone()),
                        (
                            200,
                            vec![("ValidationError".to_owned(), message.clone())]
                        ),
                        "case {case:?}: expected the entry's own failure to state the rule, \
                         got {status} with body {body:?}"
                    );
                }
                assert_eq!(
                    served,
                    Value::Null,
                    "case {case:?}: expected the refused entry to store no record, got \
                     {served:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_event_time_feature_is_held_to_the_rule_every_feature_of_its_type_is() {
    // The same value, posted for the group's event-time feature and for another feature of
    // the same declared type, earns the SAME refusal — the one difference being the name of
    // the feature it was stated for. The event-time feature is no exemption from the type
    // rule: it is a feature of the group, declared `Fractional` here, and a value that type
    // cannot hold is refused wherever it is stated.
    let iso = "2035-01-01T00:00:00Z";
    for (case, record, refused_feature) in [
        (
            "the ISO-8601 string posted for the Fractional event-time feature",
            json!([
                feature(FRACTIONAL_IDENTIFIER_FEATURE, IDENTIFIER),
                feature(FRACTIONAL_EVENT_TIME_FEATURE, iso),
                feature(WEIGHT_FEATURE, "70.5")
            ]),
            FRACTIONAL_EVENT_TIME_FEATURE,
        ),
        (
            "the same string posted for another Fractional feature of the group",
            json!([
                feature(FRACTIONAL_IDENTIFIER_FEATURE, IDENTIFIER),
                feature(FRACTIONAL_EVENT_TIME_FEATURE, "2051222400"),
                feature(WEIGHT_FEATURE, iso)
            ]),
            WEIGHT_FEATURE,
        ),
    ] {
        let emulator = Emulator::new();
        let (status, body) = emulator.put_record(FRACTIONAL_GROUP, &record).await;
        let code = error_code(&body);
        let text = error_message(&body);
        assert_eq!(
            (status, code.as_str(), text.as_str()),
            (
                400,
                "ValidationError",
                unparseable_fractional(refused_feature).as_str()
            ),
            "case {case:?}: expected HTTP 400 ValidationError naming {refused_feature:?}, got \
             {status} {code:?} with message {text:?}"
        );
        assert_eq!(
            emulator
                .served_value(FRACTIONAL_GROUP, FRACTIONAL_EVENT_TIME_FEATURE)
                .await,
            Value::Null,
            "case {case:?}: expected the refused write to store no record"
        );
    }
}
