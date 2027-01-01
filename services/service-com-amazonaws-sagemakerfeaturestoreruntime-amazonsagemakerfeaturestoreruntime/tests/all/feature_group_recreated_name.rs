// SPDX-License-Identifier: CC0-1.0

//! What this data plane holds for a feature group NAME that a deleted feature group once
//! held, and a feature group created later holds again.
//!
//! RULE: a feature group's OnlineStore belongs to that GROUP, not to its name — deleting the
//! group destroys the records written to it ("Data cannot be accessed from the OnlineStore
//! immediately after DeleteFeatureGroup is called"), and a feature group created afterwards
//! under the same name, which is free again the moment the first one is deleted, is a
//! different feature group that starts out holding no record at all. So every read of this
//! plane reports nothing for it, every partial update refuses the record as absent, and the
//! first whole-record write to it is ordered against nothing. A re-registration of a LIVE
//! group's definition is not a new group: the control plane describing the same group
//! afresh leaves its records exactly where they were.
//!
//! The runtime API has no call that creates or deletes a feature group, so the sequence is
//! driven the way the SageMaker control plane drives it: `CreateFeatureGroup` registers the
//! definition in the shared feature-group directory and `DeleteFeatureGroup` forgets it
//! (`service_common::feature_store_groups`). Everything else goes through the real front
//! door — the multi-service router, the restJson1 protocol and the modelled constraint
//! validation — so what is asserted is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{
    FeatureDefinitionRecord, FeatureGroupDirectory, FeatureGroupRecord, FEATURE_TYPE_STRING,
};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group name every case reuses: one group is created under it, deleted, and
/// another created under it again.
const GROUP: &str = "orders";

/// The group's `RecordIdentifierFeatureName`, as its definition fixes it.
const IDENTIFIER_FEATURE: &str = "record_id";

/// The group's `EventTimeFeatureName`.
const EVENT_TIME_FEATURE: &str = "event_time";

/// The feature the FIRST group declares and the second one does not, so a record of the
/// first carries a column outside the second's schema.
const FIRST_ONLY_FEATURE: &str = "colour";

/// The feature the SECOND group declares.
const SECOND_ONLY_FEATURE: &str = "size";

/// The record the first group is ingested with.
const RECORD: &str = "C1";

/// The event time the first group's record carries.
const EVENT_TIME: &str = "2024-06-01T00:00:00Z";

/// An event time EARLIER than [`EVENT_TIME`]: a write carrying it would be judged historic
/// against the first group's record, and is the FIRST write of the second group.
const EARLIER_EVENT_TIME: &str = "2024-01-01T00:00:00Z";

/// One call of this data plane made against the recreated feature group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    GetRecord,
    BatchGetRecord,
    ListRecords,
    UpdateRecord,
    DeleteRecord,
}

/// A booted emulator holding this service only.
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
        Self { engine, router }
    }

    /// Create a feature group the way the SageMaker control plane's `CreateFeatureGroup`
    /// does: by registering its definition in the ONE shared directory this data plane
    /// resolves names against. `declares` is the feature its `FeatureDefinitions` declare
    /// beside the two names its definition fixes.
    fn create_feature_group(&self, name: &str, declares: &str) {
        self.engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: name.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:123456789012:feature-group/{name}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: vec![
                    FeatureDefinitionRecord {
                        feature_name: IDENTIFIER_FEATURE.to_owned(),
                        feature_type: FEATURE_TYPE_STRING.to_owned(),
                        collection_type: None,
                    },
                    FeatureDefinitionRecord {
                        feature_name: EVENT_TIME_FEATURE.to_owned(),
                        feature_type: FEATURE_TYPE_STRING.to_owned(),
                        collection_type: None,
                    },
                    FeatureDefinitionRecord {
                        feature_name: declares.to_owned(),
                        feature_type: FEATURE_TYPE_STRING.to_owned(),
                        collection_type: None,
                    },
                ],
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
    }

    /// Delete the feature group the way `DeleteFeatureGroup` does: the data plane resolves a
    /// group only through the shared directory, so dropping its record is what withdraws the
    /// OnlineStore from it.
    fn delete_feature_group(&self, name: &str) {
        self.engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .forget(name);
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        // The SigV4 credential scope is how the router picks the claiming service: the
        // 4th field is this service's signing name.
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

    /// `PutRecord` of `RECORD` into `group`, carrying `event_time` and a value under the
    /// feature `declares` names.
    async fn put_record(&self, group: &str, event_time: &str, declares: &str) -> (u16, Value) {
        self.send(
            "PUT",
            &format!("/FeatureGroup/{group}"),
            Some(json!({ "Record": [
                feature(IDENTIFIER_FEATURE, RECORD),
                feature(EVENT_TIME_FEATURE, event_time),
                feature(declares, "written")
            ] })),
        )
        .await
    }

    async fn get_record(&self, group: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!("/FeatureGroup/{group}?RecordIdentifierValueAsString={RECORD}"),
            None,
        )
        .await
    }

    /// `GetRecord` projecting the ONE feature `name` names.
    async fn get_record_projected(&self, group: &str, name: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!(
                "/FeatureGroup/{group}?RecordIdentifierValueAsString={RECORD}&FeatureName={name}"
            ),
            None,
        )
        .await
    }

    /// Perform `call` against `group`, as a client sends it.
    async fn perform(&self, call: Call, group: &str) -> (u16, Value) {
        match call {
            Call::GetRecord => self.get_record(group).await,
            Call::BatchGetRecord => {
                self.send(
                    "POST",
                    "/BatchGetRecord",
                    Some(json!({ "Identifiers": [{
                        "FeatureGroupName": group,
                        "RecordIdentifiersValueAsString": [RECORD]
                    }] })),
                )
                .await
            }
            Call::ListRecords => {
                self.send(
                    "POST",
                    &format!("/FeatureGroup/{group}/ListRecords"),
                    Some(json!({})),
                )
                .await
            }
            Call::UpdateRecord => {
                self.send(
                    "POST",
                    &format!("/FeatureGroup/{group}/Record"),
                    Some(json!({
                        "RecordIdentifierValueAsString": RECORD,
                        "Features": [feature(SECOND_ONLY_FEATURE, "updated")]
                    })),
                )
                .await
            }
            Call::DeleteRecord => {
                self.send(
                    "DELETE",
                    &format!(
                        "/FeatureGroup/{group}?RecordIdentifierValueAsString={RECORD}\
                         &EventTime={EVENT_TIME}&DeletionMode=HardDelete"
                    ),
                    None,
                )
                .await
            }
        }
    }

    /// Create a group under [`GROUP`] declaring [`FIRST_ONLY_FEATURE`], ingest [`RECORD`]
    /// into it and read it back, so every case starts from a group whose OnlineStore
    /// demonstrably holds that record.
    async fn with_a_group_whose_record_was_ingested(&self) {
        self.create_feature_group(GROUP, FIRST_ONLY_FEATURE);
        let (status, body) = self.put_record(GROUP, EVENT_TIME, FIRST_ONLY_FEATURE).await;
        assert_eq!(
            status, 200,
            "the first group's PutRecord: expected 200, got {status} ({body})"
        );
        let (status, body) = self.get_record(GROUP).await;
        assert!(
            status == 200 && record_feature(&body, FIRST_ONLY_FEATURE).is_some(),
            "the first group's GetRecord: expected 200 with the ingested record, got \
             {status} ({body})"
        );
    }
}

/// One `FeatureValue` with a scalar value.
fn feature(name: &str, value: &str) -> Value {
    json!({ "FeatureName": name, "ValueAsString": value })
}

/// The `ValueAsString` the response's `Record` carries for the feature `name` names, or
/// `None` when the response carries no such feature value at all.
fn record_feature(body: &Value, name: &str) -> Option<String> {
    body.get("Record")?
        .as_array()?
        .iter()
        .find(|value| value["FeatureName"].as_str() == Some(name))
        .and_then(|value| value["ValueAsString"].as_str())
        .map(ToOwned::to_owned)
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

/// How many records of the feature group `call`'s response reports: the output member each
/// operation reports them in (`GetRecord$Record`, `BatchGetRecord$Records`,
/// `ListRecords$RecordIdentifiers`). The two calls that report no record at all answer with
/// their status alone.
fn reported_records(call: Call, body: &Value) -> usize {
    match call {
        Call::GetRecord => usize::from(
            !body
                .get("Record")
                .cloned()
                .unwrap_or(Value::Null)
                .is_null(),
        ),
        Call::BatchGetRecord => body
            .get("Records")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        Call::ListRecords => body
            .get("RecordIdentifiers")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        Call::UpdateRecord | Call::DeleteRecord => 0,
    }
}

/// Every operation of this plane that reports or updates a record reports the recreated
/// feature group as holding nothing under the identifier the DELETED group held.
#[tokio::test]
async fn no_call_serves_a_deleted_feature_group_s_record_as_the_recreated_group_s() {
    // The class the rule spans: every call that reads or updates one record, each run
    // against a feature group created under a name whose previous group held `RECORD`.
    //
    // (case, the call, its expected status, its expected wire error code)
    let rows: [(&str, Call, u16, &str); 5] = [
        // "If no Record with RecordIdentifierValue is found, then an empty result is
        // returned" — the new group holds none.
        ("the single-record read", Call::GetRecord, 200, ""),
        ("the batch read", Call::BatchGetRecord, 200, ""),
        ("the listing", Call::ListRecords, 200, ""),
        // "The record must already exist. If the record does not exist or has been
        // soft-deleted, the operation returns a ResourceNotFound error."
        (
            "the partial update",
            Call::UpdateRecord,
            404,
            "ResourceNotFound",
        ),
        // A deletion of a record that does not exist is no defect of the request: there is
        // simply nothing online to remove.
        ("the deletion", Call::DeleteRecord, 200, ""),
    ];

    for (case, call, expected_status, expected_code) in rows {
        let emulator = Emulator::new();
        emulator.with_a_group_whose_record_was_ingested().await;
        emulator.delete_feature_group(GROUP);
        // A NEW feature group under the same name, declaring a different schema and
        // holding nothing.
        emulator.create_feature_group(GROUP, SECOND_ONLY_FEATURE);

        let (status, body) = emulator.perform(call, GROUP).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} ({body})"
        );
        let code = error_code(&body);
        assert_eq!(
            code, expected_code,
            "case {case:?}: expected error code {expected_code:?}, got {code:?} ({body})"
        );
        let reported = reported_records(call, &body);
        assert_eq!(
            reported, 0,
            "case {case:?}: expected no record of the deleted group to be reported, got \
             {reported} ({body})"
        );
        // Whatever the call answered, the record stays absent from the recreated group.
        let (status, body) = emulator.get_record(GROUP).await;
        assert!(
            status == 200
                && body
                    .get("Record")
                    .cloned()
                    .unwrap_or(Value::Null)
                    .is_null(),
            "case {case:?}: expected the recreated group to hold no record after the call, \
             got {status} ({body})"
        );
    }
}

/// The first whole-record write to a recreated feature group is ordered against NOTHING,
/// whatever event time the deleted group's record carried: "If a new record's EventTime is
/// greater, the new record is written to both the OnlineStore and OfflineStore" compares a
/// write against a record the group HOLDS, and the new group holds none.
#[tokio::test]
async fn the_first_write_to_a_recreated_feature_group_is_never_historic() {
    // (case, the event time the write carries, relative to the deleted record's)
    let rows: [(&str, &str); 3] = [
        ("an event time earlier than the deleted record's", EARLIER_EVENT_TIME),
        ("the same event time as the deleted record's", EVENT_TIME),
        ("a later event time", "2025-01-01T00:00:00Z"),
    ];

    for (case, event_time) in rows {
        let emulator = Emulator::new();
        emulator.with_a_group_whose_record_was_ingested().await;
        emulator.delete_feature_group(GROUP);
        emulator.create_feature_group(GROUP, SECOND_ONLY_FEATURE);

        let (status, body) = emulator
            .put_record(GROUP, event_time, SECOND_ONLY_FEATURE)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutRecord 200, got {status} ({body})"
        );

        let (status, body) = emulator.get_record(GROUP).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRecord 200, got {status} ({body})"
        );
        let written = record_feature(&body, SECOND_ONLY_FEATURE);
        assert_eq!(
            written.as_deref(),
            Some("written"),
            "case {case:?}: expected the new group's own record to be stored, got {written:?} \
             ({body})"
        );
        let stale = record_feature(&body, FIRST_ONLY_FEATURE);
        assert_eq!(
            stale, None,
            "case {case:?}: expected no feature of the deleted group's record, got \
             {stale:?} ({body})"
        );
        let stored_event_time = record_feature(&body, EVENT_TIME_FEATURE);
        assert_eq!(
            stored_event_time.as_deref(),
            Some(event_time),
            "case {case:?}: expected the stored event time {event_time:?}, got \
             {stored_event_time:?} ({body})"
        );
    }
}

/// A read of a recreated group never serves a column outside the group's own schema: the
/// unprojected read reports nothing, so it cannot report a feature the projected read is
/// refused for.
#[tokio::test]
async fn a_recreated_group_serves_no_feature_its_own_schema_does_not_declare() {
    let emulator = Emulator::new();
    emulator.with_a_group_whose_record_was_ingested().await;
    emulator.delete_feature_group(GROUP);
    emulator.create_feature_group(GROUP, SECOND_ONLY_FEATURE);

    // (case, the feature the read projects, the expected status)
    let rows: [(&str, &str, u16); 2] = [
        // The second group declares this one, so the projection is admitted and answers
        // the empty result of a record that is not there.
        (
            "a feature the recreated group declares",
            SECOND_ONLY_FEATURE,
            200,
        ),
        // Only the DELETED group declared this one, so it names no column of the group the
        // name denotes now.
        (
            "a feature only the deleted group declared",
            FIRST_ONLY_FEATURE,
            400,
        ),
    ];
    for (case, projected, expected_status) in rows {
        let (status, body) = emulator.get_record_projected(GROUP, projected).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} ({body})"
        );
        assert!(
            record_feature(&body, projected).is_none(),
            "case {case:?}: expected no value for {projected:?}, got {body}"
        );
    }

    // The unprojected read serves no column either, which is what makes the two answers
    // consistent.
    let (status, body) = emulator.get_record(GROUP).await;
    assert!(
        status == 200
            && body
                .get("Record")
                .cloned()
                .unwrap_or(Value::Null)
                .is_null(),
        "case \"the unprojected read\": expected 200 with no record, got {status} ({body})"
    );
}

/// The control plane DESCRIBING a live feature group afresh is not a new feature group: its
/// records stay exactly where they were, and so do the records of every other group.
#[tokio::test]
async fn a_live_group_keeps_its_records_when_its_definition_is_registered_again() {
    let emulator = Emulator::new();
    emulator.with_a_group_whose_record_was_ingested().await;
    // A second group, untouched by anything that happens to the first, so a withdrawal
    // cannot be a blanket one.
    let other = "customers";
    emulator.create_feature_group(other, FIRST_ONLY_FEATURE);
    let (status, body) = emulator
        .put_record(other, EVENT_TIME, FIRST_ONLY_FEATURE)
        .await;
    assert_eq!(
        status, 200,
        "the second group's PutRecord: expected 200, got {status} ({body})"
    );

    // The same name registered again WITHOUT a deletion: the group's definition, restated.
    emulator.create_feature_group(GROUP, FIRST_ONLY_FEATURE);

    for group in [GROUP, other] {
        let (status, body) = emulator.get_record(group).await;
        let served = record_feature(&body, FIRST_ONLY_FEATURE);
        assert!(
            status == 200 && served.as_deref() == Some("written"),
            "case {group:?}: expected the group's own record to stand after a \
             re-registration, got {status} ({body})"
        );
    }

    // And the deletion of ONE group leaves the other group's records alone.
    emulator.delete_feature_group(GROUP);
    emulator.create_feature_group(GROUP, SECOND_ONLY_FEATURE);
    let (status, body) = emulator.get_record(GROUP).await;
    assert!(
        status == 200
            && body
                .get("Record")
                .cloned()
                .unwrap_or(Value::Null)
                .is_null(),
        "case \"the recreated group\": expected no record, got {status} ({body})"
    );
    let (status, body) = emulator.get_record(other).await;
    assert!(
        status == 200 && record_feature(&body, FIRST_ONLY_FEATURE).is_some(),
        "case \"the untouched group\": expected its record to stand, got {status} ({body})"
    );
}
