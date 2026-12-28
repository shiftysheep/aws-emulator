// SPDX-License-Identifier: CC0-1.0

//! Which columns a dataset yields, asked through both kinds of put.
//!
//! RULE: a dataset's columns are its schema document parsed, and a dataset registered
//! without a schema has no columns — one reading ([`super::Dataset::columns`]) however the
//! caller reached the dataset, so the records of one dataset are judged by one column list
//! whether they arrived through a metadata put, which addresses the dataset by its own ARN,
//! or through an event stream, which reaches it through the tracker's dataset group.
//!
//! The suite drives one operation from each of those two routes — `PutItems` and
//! `PutEvents` — through the production router over the SAME schema document, so what it
//! asserts is what a client sees: the status, the `x-amzn-errortype` and the whole
//! `message` of a record that does not fit the document's columns, and the record the store
//! retains for one that does. The two routes are compared against each other as well as
//! against the expected answer, so a column list read differently on one of them fails the
//! suite rather than passing unnoticed in three operations or in two.
//!
//! The rows are a table. They differ along what the rule generalises over: whether the
//! dataset carries a schema at all, how many columns its document declares, which Avro type
//! a declared column is required with, and whether the document is an Avro record that
//! declares columns at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{
    schema_columns, service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState,
    DatasetType, MetadataKind,
};

/// The region the request's SigV4 credential scope names; nothing in this service is
/// regional, so the scope only routes the request.
const REGION: &str = "us-east-1";

/// The dataset group both datasets of a row belong to, as `CreateEventTracker` recorded it
/// for the tracker: a Personalize dataset group's ARN resource is `dataset-group/<name>`.
const GROUP: &str = "arn:aws:personalize:us-east-1:123456789012:dataset-group/demo";

/// The tracking id the control plane would have minted for that group's tracker.
const TRACKING_ID: &str = "tracker-1";

/// One wire answer, reduced to what a client can branch on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: String,
}

impl Reply {
    /// The `message` of a refusal, or the empty string for an answer carrying none.
    fn message(&self) -> String {
        serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|body| {
                body.get("message")
                    .or_else(|| body.get("Message"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }
}

/// This service alone on a fresh engine, driven in-process through the production router.
/// The engine is kept so the suite can seed the registry the control plane fills
/// (`CreateDataset` / `CreateEventTracker` live in the `personalize` service) and read back
/// what a put persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so nothing is verified. The header is still what routes the request.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn post(&self, uri: &str, body: &Value) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/personalize/aws4_request, \
             SignedHeaders=host, Signature=deadbeef"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", format!("personalize-events.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        Reply {
            status,
            error_type,
            body,
        }
    }

    fn store(
        &self,
    ) -> ::engine::ServiceState<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState> {
        service_state(&*self.engine).expect("the shared engine holds this service's store")
    }

    /// Register the group's event tracker, as `CreateEventTracker` does.
    fn seed_tracker(&self) {
        self.store()
            .lock()
            .register_event_tracker(TRACKING_ID, Some(GROUP.to_string()))
            .expect("the store accepts the tracker");
    }

    /// Register a dataset carrying the schema document the control plane associated with it,
    /// as `CreateDataset` does.
    fn seed_dataset(&self, dataset_arn: &str, schema: Option<&str>) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset")
            .schema = schema.map(str::to_string);
    }

    /// The columns the store answers for the dataset `dataset_arn`, through the accessor
    /// both put routes read them with.
    fn columns_of(&self, dataset_arn: &str) -> Vec<String> {
        let store = self.store();
        let guard = store.lock();
        guard
            .datasets
            .get(dataset_arn)
            .map(|dataset| {
                dataset
                    .columns()
                    .into_iter()
                    .map(|column| column.name)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The ids the dataset holds in its items collection, in the store's own order.
    fn stored_item_ids(&self, dataset_arn: &str) -> Vec<String> {
        let store = self.store();
        let guard = store.lock();
        guard
            .datasets
            .get(dataset_arn)
            .map(|dataset| {
                dataset
                    .records(MetadataKind::Items)
                    .keys()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `properties` of every record the tracker's item-interaction stream retains, in
    /// ingestion order.
    fn stored_event_properties(&self) -> Vec<Option<Value>> {
        let store = self.store();
        let guard = store.lock();
        guard
            .event_trackers
            .get(TRACKING_ID)
            .map(|tracker| {
                tracker
                    .events
                    .iter()
                    .map(|event| event.properties.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A Personalize dataset ARN of the group above: the resource of a dataset ARN is
/// `dataset/<dataset group name>/<DATASET_TYPE>`, so a dataset's identity inside its group
/// is its type.
fn dataset_arn(dataset_type: DatasetType) -> String {
    format!(
        "arn:aws:personalize:{REGION}:123456789012:dataset/demo/{}",
        dataset_type.as_str().to_ascii_uppercase()
    )
}

/// Which put a probe goes through — the two routes that used to read a dataset's columns
/// with a chain of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// `PutItems`: the dataset is addressed by its own ARN.
    MetadataPut,
    /// `PutEvents`: the dataset is reached through the tracker's dataset group.
    EventStream,
}

impl Route {
    const ALL: [Route; 2] = [Route::MetadataPut, Route::EventStream];

    fn uri(self) -> &'static str {
        match self {
            Route::MetadataPut => "/items",
            Route::EventStream => "/events",
        }
    }

    /// The dataset whose columns this route's records are judged against: the Items dataset
    /// for a metadata put, and the group's Item interactions dataset for an event stream.
    fn dataset_type(self) -> DatasetType {
        match self {
            Route::MetadataPut => DatasetType::Items,
            Route::EventStream => DatasetType::Interactions,
        }
    }

    /// A one-record request body for this route, carrying the `properties` string the probe
    /// states and nothing else beyond the members the model requires.
    fn body(self, id: &str, properties: &str) -> Value {
        match self {
            Route::MetadataPut => json!({
                "datasetArn": dataset_arn(self.dataset_type()),
                "items": [{ "itemId": id, "properties": properties }],
            }),
            Route::EventStream => json!({
                "trackingId": TRACKING_ID,
                "sessionId": "session-1",
                "userId": "user-1",
                "eventList": [{
                    "eventId": id,
                    "eventType": "click",
                    "sentAt": 1_764_000_000.0,
                    "itemId": "item-1",
                    "properties": properties,
                }],
            }),
        }
    }
}

/// One row: a schema document as the control plane recorded it, with the columns it
/// declares and the one column a record must carry a value for.
struct Row {
    case: &'static str,
    /// `None` is a dataset registered without a schema.
    schema: Option<&'static str>,
    /// The field names the document declares, in its own order.
    columns: &'static [&'static str],
    /// The column no record may leave unset, as a refusal states it (the normal form both
    /// spellings fold to), or `None` when the document constrains nothing.
    required_column: Option<&'static str>,
    /// A `properties` payload that fits every column the document declares.
    fitting_properties: &'static str,
}

/// The rows. Each document is the Avro record a Personalize schema is written as, with the
/// identifier columns left out on purpose: those are the columns each kind of record fills
/// from its OWN members, and the two routes exempt different ones, so a document declaring
/// none of them is judged identically on both.
const ROWS: [Row; 5] = [
    Row {
        case: "a required int column beside an optional string column",
        schema: Some(
            r#"{"type":"record","name":"Columns",
            "namespace":"com.amazonaws.personalize.schema","fields":[
            {"name":"NUMBER_OF_RATINGS","type":"int"},
            {"name":"DISCOUNT","type":["null","string"]}],"version":"1.0"}"#,
        ),
        columns: &["NUMBER_OF_RATINGS", "DISCOUNT"],
        required_column: Some("numberofratings"),
        fitting_properties: r#"{"numberOfRatings":"12"}"#,
    },
    Row {
        case: "a single required string column",
        schema: Some(
            r#"{"type":"record","name":"Columns",
            "namespace":"com.amazonaws.personalize.schema","fields":[
            {"name":"CATEGORY_L1","type":"string"}],"version":"1.0"}"#,
        ),
        columns: &["CATEGORY_L1"],
        required_column: Some("categoryl1"),
        fitting_properties: r#"{"categoryL1":"shoes"}"#,
    },
    Row {
        case: "a schema document declaring no fields at all",
        schema: Some(
            r#"{"type":"record","name":"Columns",
            "namespace":"com.amazonaws.personalize.schema","fields":[],"version":"1.0"}"#,
        ),
        columns: &[],
        required_column: None,
        fitting_properties: "{}",
    },
    Row {
        case: "a recorded document that is not an Avro record",
        schema: Some(r#""not a schema document""#),
        columns: &[],
        required_column: None,
        fitting_properties: r#"{"numberOfRatings":"12"}"#,
    },
    Row {
        case: "a dataset registered without a schema",
        schema: None,
        columns: &[],
        required_column: None,
        fitting_properties: r#"{"numberOfRatings":"12"}"#,
    },
];

/// RULE: a dataset's columns are its schema document parsed and none when it has no schema,
/// read the same way whether the dataset was addressed by its own ARN (`PutItems`) or
/// reached through the tracker's dataset group (`PutEvents`) — so the same document makes
/// the same record fit or not fit on both routes, with the same status, error type and
/// message.
#[tokio::test]
async fn both_kinds_of_put_judge_a_record_against_one_reading_of_the_datasets_columns() {
    for row in &ROWS {
        // One row, one emulator: each row records a different document for the same two
        // dataset ARNs of the one group a tracker can be registered for.
        let emulator = Emulator::new();
        emulator.seed_tracker();
        for route in Route::ALL {
            emulator.seed_dataset(&dataset_arn(route.dataset_type()), row.schema);
        }

        // The accessor itself, asked of the dataset each route reaches: the document's
        // fields in its own order, and nothing for a dataset carrying no usable document.
        let expected_columns: Vec<String> = row.columns.iter().map(|name| name.to_string()).collect();
        for route in Route::ALL {
            let arn = dataset_arn(route.dataset_type());
            let columns = emulator.columns_of(&arn);
            assert_eq!(
                columns, expected_columns,
                "case {:?} on {}: expected the columns {expected_columns:?}, got {columns:?}",
                row.case,
                route.uri()
            );
            // The parse the accessor performs is `schema_columns` of the recorded document.
            let parsed: Vec<String> = row
                .schema
                .map(|document| {
                    schema_columns(document)
                        .into_iter()
                        .map(|column| column.name)
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                columns, parsed,
                "case {:?} on {}: the accessor must answer the document parsed, {parsed:?}, got {columns:?}",
                row.case,
                route.uri()
            );
        }

        // Probe 1: an empty `properties` map, which leaves every declared column unset.
        let mut empty_replies = Vec::new();
        for route in Route::ALL {
            let reply = emulator.post(route.uri(), &route.body("probe-empty", "{}")).await;
            empty_replies.push((route, reply));
        }
        for (route, reply) in &empty_replies {
            let case = format!("{:?} on {}, with no properties set", row.case, route.uri());
            match row.required_column {
                Some(column) => {
                    // Written out here rather than read from the service, so a reworded or
                    // differently derived column list fails this suite.
                    let expected =
                        format!("Schema validation failed with {column}: missing required attribute");
                    assert_eq!(
                        reply.status, 400,
                        "case {case:?}: expected HTTP 400, got {} / {:?} {:?}",
                        reply.status, reply.error_type, reply.body
                    );
                    assert_eq!(
                        reply.error_type, "InvalidInputException",
                        "case {case:?}: expected the error type InvalidInputException, got {:?}",
                        reply.error_type
                    );
                    assert_eq!(
                        reply.message(),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        reply.message()
                    );
                }
                None => assert_eq!(
                    reply.status, 200,
                    "case {case:?}: a dataset with no columns constrains nothing, so HTTP 200 \
                     was expected, got {} / {:?} {:?}",
                    reply.status, reply.error_type, reply.body
                ),
            }
        }
        // The two routes answered the SAME thing, which is what one reading of the columns
        // means: a drift on either route shows up here even if the row's own expectation
        // were ever relaxed.
        let (metadata, stream) = (&empty_replies[0].1, &empty_replies[1].1);
        assert_eq!(
            (metadata.status, metadata.error_type.as_str(), metadata.message()),
            (stream.status, stream.error_type.as_str(), stream.message()),
            "case {:?}: both routes read one column list, so /items answering {:?} and /events \
             answering {:?} is a drift between them",
            row.case,
            (metadata.status, &metadata.error_type, metadata.message()),
            (stream.status, &stream.error_type, stream.message())
        );

        // Probe 2: a `properties` map that fits the document's columns — accepted on both
        // routes, and the record is what the call leaves behind (this service answers an
        // empty body, so the stored record is the whole observable result).
        for route in Route::ALL {
            let case = format!(
                "{:?} on {}, with the properties {}",
                row.case,
                route.uri(),
                row.fitting_properties
            );
            let reply = emulator
                .post(route.uri(), &route.body("probe-fits", row.fitting_properties))
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected HTTP 200, got {} / {:?} {:?}",
                reply.status, reply.error_type, reply.body
            );
        }
        let items = emulator.stored_item_ids(&dataset_arn(DatasetType::Items));
        assert!(
            items.contains(&"probe-fits".to_string()),
            "case {:?}: the accepted item record is the result of the call, got {items:?}",
            row.case
        );
        // Every record the row's probes had accepted, and no other: the first probe is one
        // of them exactly when the document constrains nothing.
        let accepted = if row.required_column.is_some() { 1 } else { 2 };
        let events = emulator.stored_event_properties();
        assert_eq!(
            events.len(),
            accepted,
            "case {:?}: exactly the accepted events are retained, expected {accepted}, got \
             {events:?}",
            row.case
        );
        let fitting: Value =
            serde_json::from_str(row.fitting_properties).expect("the row's properties are JSON");
        assert_eq!(
            events.last().expect("an accepted event is retained").as_ref(),
            Some(&fitting),
            "case {:?}: the accepted event keeps the properties it was put with, {fitting:?}, \
             got {:?}",
            row.case,
            events.last()
        );
    }
}
