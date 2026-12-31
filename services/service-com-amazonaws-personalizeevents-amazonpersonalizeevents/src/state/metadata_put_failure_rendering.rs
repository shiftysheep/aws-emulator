// SPDX-License-Identifier: CC0-1.0

//! How a metadata put reports the two failures of the pass all three share, over the wire.
//!
//! RULE: `PutItems`, `PutUsers` and `PutActions` run ONE ingestion pass
//! ([`super::put_metadata_records`]), so the two failures it can answer are worded and
//! classified once for the three operations — a dataset of the put's own type that is
//! marked in use is `ResourceInUseException` (409) with the sentence naming the submitted
//! ARN ([`super::dataset_in_use_message`]), and every input fault is
//! `InvalidInputException` (400) with the pass's own message, stated against the record
//! whose `properties` could not be read — or, for a record carrying no `properties` map at
//! all, with the record-level sentence of the operation that carried it. A record that fits
//! answers 200 and is stored.
//!
//! The suite drives the three puts through the production router, so what it asserts is
//! what a client sees: the status, the `x-amzn-errortype` and the whole `message`. The
//! expected wording is written out here independently of the service's own helpers, so a
//! drift in one of them — a reworded sentence, or a fault rendered under the other error
//! class — fails this suite rather than passing unnoticed in one of the three operations.
//!
//! The rows are a table. They differ along what the rule generalises over: the operation
//! (and so the collection, the identifier member and the `properties` member a refusal is
//! stated against), the fault, the `properties` payload's JSON form, and the submitted
//! ARN's partition, region, account and dataset-group name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{
    service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState, MetadataKind,
};

/// The region the request's SigV4 credential scope names; nothing in this service is
/// regional, so the scope only routes the request.
const REGION: &str = "us-east-1";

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
/// (`CreateDataset` lives in the `personalize` service) and read back what a put persisted.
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

    /// Register a dataset as `CreateDataset` does, optionally busy the way whoever holds it
    /// (an import job) would mark it.
    fn seed_dataset(&self, dataset_arn: &str, in_use: bool) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset")
            .in_use = in_use;
    }

    /// The ids the dataset holds in its `kind` collection, in the store's own order.
    fn stored_ids(&self, dataset_arn: &str, kind: MetadataKind) -> Vec<String> {
        let store = self.store();
        let guard = store.lock();
        guard
            .datasets
            .get(dataset_arn)
            .map(|dataset| dataset.records(kind).keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// One metadata put, as a row addresses it: the route, the records member, the member a
/// record carries its own id in, and the structure whose `properties` member a refusal of
/// that member names (`smithy_query(query="shape", shape="Item,User,Action")`: each of
/// those structures has exactly that identifier member and `properties`).
struct Put {
    route: &'static str,
    kind: MetadataKind,
    collection: &'static str,
    id_member: &'static str,
    record_shape: &'static str,
}

const PUTS: [Put; 3] = [
    Put {
        route: "/items",
        kind: MetadataKind::Items,
        collection: "items",
        id_member: "itemId",
        record_shape: "Item",
    },
    Put {
        route: "/users",
        kind: MetadataKind::Users,
        collection: "users",
        id_member: "userId",
        record_shape: "User",
    },
    Put {
        route: "/actions",
        kind: MetadataKind::Actions,
        collection: "actions",
        id_member: "actionId",
        record_shape: "Action",
    },
];

impl Put {
    /// A one-record body for this put, with `properties` only when the row sends them.
    fn body(&self, dataset_arn: &str, id: &str, properties: Option<&str>) -> Value {
        let mut record = json!({ self.id_member: id });
        if let Some(properties) = properties {
            record["properties"] = json!(properties);
        }
        json!({ "datasetArn": dataset_arn, self.collection: [record] })
    }

    /// The type of dataset this put serves, upper-cased the way a dataset ARN's last
    /// segment renders it.
    fn own_segment(&self) -> String {
        self.kind.dataset_type().as_str().to_ascii_uppercase()
    }
}

/// A Personalize dataset ARN naming `segment` as its type: the resource of a dataset ARN is
/// `dataset/<dataset group name>/<DATASET_TYPE>`.
fn dataset_arn(partition: &str, region: &str, account: &str, group: &str, segment: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset/{group}/{segment}")
}

/// A `properties` map that is a JSON object and names no column of any seeded schema, so a
/// record carrying it reaches the question the row is about instead of being refused for
/// its own metadata (every metadata record must carry a map:
/// [`super::MetadataKind::missing_properties_message`]).
const ORDINARY_PROPERTIES: &str = r#"{"numberOfRatings":"12"}"#;

fn assert_refused(case: &str, reply: &Reply, status: u16, error_type: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, error_type,
        "case {case:?}: expected the error type {error_type:?}, got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.message(),
        message,
        "case {case:?}: expected the message {message:?}, got {:?}",
        reply.message()
    );
}

/// RULE: a dataset of the put's own type that is marked in use is answered by every one of
/// the three puts as `ResourceInUseException` (409) carrying ONE sentence, which names the
/// submitted ARN and nothing else, and nothing is stored.
#[tokio::test]
async fn every_metadata_put_states_an_in_use_dataset_with_the_same_sentence() {
    // The ARN shapes the fault is addressed through: the model's `datasetArn` pattern
    // (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each of these.
    let shapes: [(&str, &str, &str); 3] = [
        ("aws", "us-east-1", "123456789012"),
        ("aws-cn", "cn-north-1", "210987654321"),
        ("aws-us-gov", "us-gov-west-1", ""),
    ];
    let emulator = Emulator::new();

    for (index, (partition, region, account)) in shapes.into_iter().enumerate() {
        for put in &PUTS {
            let group = format!("busy-{index}-{}", put.collection);
            let arn = dataset_arn(partition, region, account, &group, &put.own_segment());
            emulator.seed_dataset(&arn, true);

            // Written out here rather than read from the service, so a reworded copy fails.
            let expected = format!("The dataset with the ARN {arn} is in use.");
            let case = format!("{} into the in-use dataset {arn:?}", put.route);
            let reply = emulator
                .post(
                    put.route,
                    &put.body(&arn, "record-1", Some(ORDINARY_PROPERTIES)),
                )
                .await;
            assert_refused(&case, &reply, 409, "ResourceInUseException", &expected);
            assert_eq!(
                emulator.stored_ids(&arn, put.kind),
                Vec::<String>::new(),
                "case {case:?}: a refused put must store nothing, got {:?}",
                emulator.stored_ids(&arn, put.kind)
            );
        }
    }
}

/// What a `properties` payload is, for a row of the input-fault table.
#[derive(Debug, Clone, Copy)]
enum Properties {
    /// A JSON object: a `properties` map, which the pass accepts.
    Object(&'static str),
    /// Valid JSON that is not an object, which the pass refuses against the member it
    /// arrived in.
    NotAnObject(&'static str),
    /// Not JSON at all, refused against that same member.
    Malformed(&'static str),
    /// No `properties` member at all, refused with the record-level sentence of the
    /// operation that carried the record.
    Absent,
}

/// RULE, the other half: every input fault of the shared pass is `InvalidInputException`
/// (400) with the pass's own message — the field-level refusal of `datasetArn` for an ARN
/// that resolves to no dataset, and one of the operation's own three record sentences for a
/// record whose `properties` are missing, are not JSON, or are JSON that is not an object —
/// while a record that fits answers 200 and is stored.
#[tokio::test]
async fn every_metadata_put_states_the_input_faults_of_the_shared_pass_alike() {
    let payloads: [Properties; 10] = [
        Properties::Object(r#"{"numberOfRatings":"12"}"#),
        Properties::Object("{}"),
        Properties::NotAnObject(r#"["numberOfRatings"]"#),
        Properties::NotAnObject(r#""12""#),
        Properties::NotAnObject("12"),
        Properties::NotAnObject("null"),
        Properties::NotAnObject("true"),
        Properties::Malformed("not json at all"),
        Properties::Malformed(r#"{"numberOfRatings":}"#),
        Properties::Absent,
    ];
    let emulator = Emulator::new();

    for put in &PUTS {
        // An ARN this store was never told about: the refusal of the input member, with
        // nothing from the request in it.
        let absent = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("never-registered-{}", put.collection),
            &put.own_segment(),
        );
        let case = format!("{} into an unregistered dataset", put.route);
        let reply = emulator
            .post(
                put.route,
                &put.body(&absent, "record-1", Some(ORDINARY_PROPERTIES)),
            )
            .await;
        assert_refused(
            &case,
            &reply,
            400,
            "InvalidInputException",
            "Invalid datasetArn",
        );

        let ready = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("ready-{}", put.collection),
            &put.own_segment(),
        );
        emulator.seed_dataset(&ready, false);
        for (index, payload) in payloads.into_iter().enumerate() {
            let id = format!("record-{index}");
            match payload {
                Properties::Object(properties) => {
                    let case = format!("{} carrying the properties {properties}", put.route);
                    let reply = emulator
                        .post(put.route, &put.body(&ready, &id, Some(properties)))
                        .await;
                    assert_eq!(
                        reply.status, 200,
                        "case {case:?}: expected HTTP 200, got {} / {:?} {:?}",
                        reply.status, reply.error_type, reply.body
                    );
                    assert!(
                        emulator.stored_ids(&ready, put.kind).contains(&id),
                        "case {case:?}: an accepted record is the result of the call, got {:?}",
                        emulator.stored_ids(&ready, put.kind)
                    );
                }
                Properties::NotAnObject(properties) => {
                    let case = format!("{} carrying the properties {properties}", put.route);
                    let expected = format!(
                        "Invalid JSON object for {} properties.",
                        put.record_shape.to_ascii_lowercase()
                    );
                    let reply = emulator
                        .post(put.route, &put.body(&ready, &id, Some(properties)))
                        .await;
                    assert_refused(&case, &reply, 400, "InvalidInputException", &expected);
                    assert!(
                        !emulator.stored_ids(&ready, put.kind).contains(&id),
                        "case {case:?}: a refused put must store nothing, got {:?}",
                        emulator.stored_ids(&ready, put.kind)
                    );
                }
                // Text that is not JSON at all is a DIFFERENT fault from JSON that is not an
                // object: one could not be read, the other was read and is not a map, and the
                // sentences say so. Neither carries the parser's account of where the text
                // stopped being JSON.
                Properties::Malformed(properties) => {
                    let case = format!("{} carrying the properties {properties}", put.route);
                    let expected = format!(
                        "Invalid JSON for {} properties.",
                        put.record_shape.to_ascii_lowercase()
                    );
                    let reply = emulator
                        .post(put.route, &put.body(&ready, &id, Some(properties)))
                        .await;
                    assert_refused(&case, &reply, 400, "InvalidInputException", &expected);
                    assert!(
                        !emulator.stored_ids(&ready, put.kind).contains(&id),
                        "case {case:?}: a refused put must store nothing, got {:?}",
                        emulator.stored_ids(&ready, put.kind)
                    );
                }
                // A record carrying no map at all is not a record this put can ingest, so
                // it is refused with its operation's own record-level sentence rather than
                // against the member path.
                Properties::Absent => {
                    let case = format!("{} carrying no properties member", put.route);
                    let expected =
                        format!("{} properties needs to be specified.", put.record_shape);
                    let reply = emulator.post(put.route, &put.body(&ready, &id, None)).await;
                    assert_refused(&case, &reply, 400, "InvalidInputException", &expected);
                    assert!(
                        !emulator.stored_ids(&ready, put.kind).contains(&id),
                        "case {case:?}: a refused put must store nothing, got {:?}",
                        emulator.stored_ids(&ready, put.kind)
                    );
                }
            }
        }
    }
}
