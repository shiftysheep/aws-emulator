// SPDX-License-Identifier: CC0-1.0

//! The precision an `ExpiresAt` is written at, and the TTL it is derived from.
//!
//! `ExpiresAt` is modelled a plain string with no `@timestampFormat`
//! (`smithy_query(query="shape", shape="ExpiresAt")`), so how the instant is written is the
//! service's own: Feature Store writes it as an ISO-8601 UTC instant carrying exactly THREE
//! fractional-second digits — an instant on the second closes `.000Z` — which is the width a
//! client parsing it with a fixed ISO-8601-with-milliseconds format reads. The value itself is
//! `EventTime + TtlDuration`, with the per-entry `BatchWriteRecordEntry$TtlDuration`
//! overriding the request-level one and a record under neither carrying no `ExpiresAt` at all.
//!
//! The rows span what the rule generalises over: which read reports the member (`GetRecord`
//! and `BatchGetRecord`), where the TTL came from (the request level, the entry's own, the
//! feature group's default, none at all), the declared `TtlDurationUnit` the duration is
//! stated in, and whether the event time the expiry is derived from lands on a whole second
//! or carries a fraction of its own.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol, the modelled constraint validation — so what is asserted is the wire behaviour a
//! client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature groups the rows write to: one configured with no default TTL and one whose
/// `OnlineStoreConfig` configures one.
const GROUP: &str = "customers";
const DEFAULTED_GROUP: &str = "defaulted";

/// The default TTL [`DEFAULTED_GROUP`] is configured with, in seconds (one day).
const GROUP_DEFAULT_SECS: f64 = 86_400.0;

/// The two key feature names every group this suite creates fixes.
const IDENTIFIER_FEATURE: &str = "customer_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// An event time on a whole second, well in the future so a record written under any TTL of
/// this suite is still live when it is read back.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";

/// The same instant with a fraction of its own, so the fraction a record's `ExpiresAt`
/// carries is shown to be the derived instant's rather than the event time's spelling.
const FRACTIONAL_EVENT_TIME: &str = "2035-01-01T00:00:00.250Z";

/// A booted emulator holding this service only, with both feature groups created.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        for (name, default_ttl_seconds) in
            [(GROUP, None), (DEFAULTED_GROUP, Some(GROUP_DEFAULT_SECS))]
        {
            engine
                .state::<FeatureGroupDirectory>()
                .lock()
                .register(FeatureGroupRecord {
                    name: name.to_owned(),
                    arn: format!("arn:aws:sagemaker:us-east-1:000000000000:feature-group/{name}"),
                    record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                    event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                    feature_definitions: Vec::new(),
                    online_store_enabled: true,
                    offline_store: None,
                    default_ttl_seconds,
                    creation_failed: false,
                });
        }
        Self { router }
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

    async fn batch_write_record(&self, body: Value) -> (u16, Value) {
        self.send("POST", "/BatchWriteRecord", Some(body)).await
    }

    /// The `ExpiresAt` a `GetRecord` of `identifier` in `group` reports, asking for it.
    async fn get_expires_at(&self, group: &str, identifier: &str) -> Option<String> {
        let (_, body) = self
            .send(
                "GET",
                &format!(
                    "/FeatureGroup/{group}?RecordIdentifierValueAsString={identifier}\
                     &ExpirationTimeResponse=Enabled"
                ),
                None,
            )
            .await;
        body.get("ExpiresAt")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    /// The `ExpiresAt` a `BatchGetRecord` reports per record identifier of `group`.
    async fn batch_expires_at(&self, group: &str, identifiers: &[&str]) -> Vec<Option<String>> {
        let (_, body) = self
            .send(
                "POST",
                "/BatchGetRecord",
                Some(json!({
                    "Identifiers": [
                        {
                            "FeatureGroupName": group,
                            "RecordIdentifiersValueAsString": identifiers,
                        }
                    ],
                    "ExpirationTimeResponse": "Enabled"
                })),
            )
            .await;
        let records = body
            .get("Records")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        identifiers
            .iter()
            .map(|identifier| {
                records
                    .iter()
                    .find(|record| record["RecordIdentifierValueAsString"] == json!(identifier))
                    .and_then(|record| record["ExpiresAt"].as_str())
                    .map(str::to_owned)
            })
            .collect()
    }
}

/// One `BatchWriteRecordEntry` for `group` writing `identifier` at `event_time`, with the
/// entry-level `TtlDuration` `ttl` where the row states one.
fn entry(group: &str, identifier: &str, event_time: &str, ttl: Option<Value>) -> Value {
    let mut entry = json!({
        "FeatureGroupName": group,
        "Record": [
            { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": identifier },
            { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": event_time }
        ]
    });
    if let Some(ttl) = ttl {
        entry["TtlDuration"] = ttl;
    }
    entry
}

/// RULE: every `ExpiresAt` a read reports carries exactly three fractional-second digits,
/// whichever read reports it and wherever the TTL came from — and the instant it states is
/// `EventTime + TtlDuration`, the per-entry duration overriding the request-level one.
#[tokio::test]
async fn every_expires_at_is_written_with_three_fraction_digits() {
    let emulator = Emulator::new();
    // A request-level duration of three days, one entry overriding it with ninety minutes,
    // one entry in a group whose definition configures a default of one day, and one entry
    // under no duration at all.
    let (status, answered) = emulator
        .batch_write_record(json!({
            "TtlDuration": { "Unit": "Days", "Value": 3 },
            "Entries": [
                entry(GROUP, "pkg-default", EVENT_TIME, None),
                entry(
                    GROUP,
                    "pkg-own",
                    EVENT_TIME,
                    Some(json!({ "Unit": "Minutes", "Value": 90 }))
                ),
                entry(GROUP, "pkg-fractional", FRACTIONAL_EVENT_TIME, None),
            ],
        }))
        .await;
    assert_eq!(
        (status, answered["Errors"].clone()),
        (200, json!([])),
        "the seeding batch must be served, got {status} with {answered:?}"
    );

    // (case, the identifier, the ExpiresAt the TTL above derives)
    let rows = [
        (
            "the request-level TtlDuration of three days",
            "pkg-default",
            Some("2035-01-04T00:00:00.000Z"),
        ),
        (
            "the entry's own TtlDuration of ninety minutes",
            "pkg-own",
            Some("2035-01-01T01:30:00.000Z"),
        ),
        (
            "an event time carrying a fraction of its own",
            "pkg-fractional",
            Some("2035-01-04T00:00:00.250Z"),
        ),
    ];
    for (case, identifier, expected) in rows {
        let read = emulator.get_expires_at(GROUP, identifier).await;
        assert_eq!(
            read.as_deref(),
            expected,
            "case {case:?}: expected GetRecord to report ExpiresAt {expected:?}, got {read:?}"
        );
    }

    // The BATCH read reports the same instants, in the same spelling: one serializer for both
    // response paths.
    let batched = emulator
        .batch_expires_at(GROUP, &["pkg-default", "pkg-own", "pkg-fractional"])
        .await;
    let expected: Vec<Option<String>> = rows
        .iter()
        .map(|(_, _, at)| at.map(str::to_owned))
        .collect();
    assert_eq!(
        batched, expected,
        "case \"BatchGetRecord\": expected {expected:?}, got {batched:?}"
    );
}

/// RULE: the same three-digit fraction is written whichever declared `TtlDurationUnit` the
/// duration is stated in, and for the DEFAULT a feature group configures — while a record
/// under no duration at all reports no `ExpiresAt`.
#[tokio::test]
async fn the_fraction_is_written_for_every_duration_unit_and_for_the_group_default() {
    // The units the model's `TtlDurationUnit` enum declares
    // (`smithy_query(query="shape", shape="TtlDurationUnit")`), each with the instant one of
    // them derives from [`EVENT_TIME`].
    //
    // (case, unit, value, the ExpiresAt it derives)
    let units = [
        ("seconds", "Seconds", 30, "2035-01-01T00:00:30.000Z"),
        ("minutes", "Minutes", 90, "2035-01-01T01:30:00.000Z"),
        ("hours", "Hours", 5, "2035-01-01T05:00:00.000Z"),
        ("days", "Days", 3, "2035-01-04T00:00:00.000Z"),
        ("weeks", "Weeks", 2, "2035-01-15T00:00:00.000Z"),
    ];
    for (case, unit, value, expected) in units {
        let emulator = Emulator::new();
        let (status, answered) = emulator
            .batch_write_record(json!({
                "Entries": [entry(
                    GROUP,
                    "C1",
                    EVENT_TIME,
                    Some(json!({ "Unit": unit, "Value": value }))
                )],
            }))
            .await;
        assert_eq!(
            (status, answered["Errors"].clone()),
            (200, json!([])),
            "case {case:?}: the write must be served, got {status} with {answered:?}"
        );
        let read = emulator.get_expires_at(GROUP, "C1").await;
        assert_eq!(
            read.as_deref(),
            Some(expected),
            "case {case:?}: expected ExpiresAt {expected:?}, got {read:?}"
        );
    }

    // The group's own default, which a write that states no duration is stored under.
    let emulator = Emulator::new();
    let (status, answered) = emulator
        .batch_write_record(json!({
            "Entries": [
                entry(DEFAULTED_GROUP, "C1", EVENT_TIME, None),
                entry(GROUP, "C1", EVENT_TIME, None),
            ],
        }))
        .await;
    assert_eq!(
        (status, answered["Errors"].clone()),
        (200, json!([])),
        "case \"the group default\": the write must be served, got {status} with {answered:?}"
    );
    let defaulted = emulator.get_expires_at(DEFAULTED_GROUP, "C1").await;
    assert_eq!(
        defaulted.as_deref(),
        Some("2035-01-02T00:00:00.000Z"),
        "case \"the group default\": expected the configured default to derive an ExpiresAt \
         carrying three fraction digits, got {defaulted:?}"
    );
    let none = emulator.get_expires_at(GROUP, "C1").await;
    assert_eq!(
        none, None,
        "case \"no TtlDuration at all\": expected no ExpiresAt, got {none:?}"
    );
}
