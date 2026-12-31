// SPDX-License-Identifier: CC0-1.0

//! Which of a metadata put's refusals comes first, over the wire.
//!
//! RULE: a metadata put answers in the order of what each question is about. What the
//! submitted `datasetArn` NAMES comes first, because the string alone answers it: a dataset
//! ARN states the dataset's type in its own resource, so an ARN naming a type the put does
//! not serve is refused `InvalidInputException` (400, worded by the operation carrying the
//! records) whether or not any dataset is registered for it and whether or not that dataset
//! is in use. The RECORDS it was handed come next, since what a record carries is a question
//! about the record alone. Only then is the ARN resolved against this store, and the
//! dataset's transient busy state answered last of all: being busy is the one fault a later
//! call can get past, so it never displaces a fault no retry could clear.
//!
//! The suite drives the three puts through the production router, so what it asserts is
//! what a client sees — the status, the `x-amzn-errortype` and the `message` — and reads
//! back through the shared engine's store what a refused call must not have persisted.
//!
//! The rows are a table. They differ along what the rule generalises over: the operation
//! (and so the type its records are), the type the in-use dataset IS — every published
//! type the put does not serve, in the casing a dataset ARN renders it and in the lower
//! case the control plane documents as equivalent, plus segments naming no published type
//! at all — and the ARN's partition, region, account and dataset-group name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{
    service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState, DatasetType,
    MetadataKind,
};

/// The region the request's SigV4 credential scope names. Nothing in this service is
/// regional; the scope is what routes the request.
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

/// One metadata put, as a row addresses it: the route, the records member and the member a
/// record of it carries its own id in (`smithy_query(query="shape", shape="Item,User,
/// Action")`).
struct Put {
    route: &'static str,
    kind: MetadataKind,
    collection: &'static str,
    id_member: &'static str,
}

const PUTS: [Put; 3] = [
    Put {
        route: "/items",
        kind: MetadataKind::Items,
        collection: "items",
        id_member: "itemId",
    },
    Put {
        route: "/users",
        kind: MetadataKind::Users,
        collection: "users",
        id_member: "userId",
    },
    Put {
        route: "/actions",
        kind: MetadataKind::Actions,
        collection: "actions",
        id_member: "actionId",
    },
];

impl Put {
    /// A minimal one-record body for this put: a record carrying a `properties` map, which
    /// is what every metadata record must carry
    /// ([`crate::state::MetadataKind::missing_properties_message`]), so the call reaches
    /// the question about its TARGET rather than being refused for its record.
    fn body(&self, dataset_arn: &str, id: &str) -> Value {
        json!({
            "datasetArn": dataset_arn,
            self.collection: [{ self.id_member: id, "properties": ORDINARY_PROPERTIES }],
        })
    }

    /// A batch of `size` records for this put, of which the one at index `without` carries
    /// no `properties` member. An index no record of the batch is at leaves every record
    /// carrying its map.
    fn batch_body(&self, dataset_arn: &str, size: usize, without: usize) -> Value {
        let records: Vec<Value> = (0..size)
            .map(|index| {
                let mut record = json!({ self.id_member: format!("record-{index}") });
                if index != without {
                    record["properties"] = json!(ORDINARY_PROPERTIES);
                }
                record
            })
            .collect();
        json!({ "datasetArn": dataset_arn, self.collection: records })
    }

    /// What this put answers for a record carrying no `properties` map: a sentence naming
    /// the record TYPE it carries, written out here independently of the service's own
    /// helper so a drift in that helper fails this suite.
    fn missing_properties_message(&self) -> String {
        let record_shape = match self.kind {
            MetadataKind::Items => "Item",
            MetadataKind::Users => "User",
            MetadataKind::Actions => "Action",
        };
        format!("{record_shape} properties needs to be specified.")
    }

    /// The type of dataset this put serves, upper-cased the way a dataset ARN's last
    /// segment renders it.
    fn own_segment(&self) -> String {
        self.kind.dataset_type().as_str().to_ascii_uppercase()
    }

    /// What this put answers for a `datasetArn` that RESOLVES but names a dataset of
    /// another type, written out here independently of the service's own helper so a drift
    /// in that helper fails this suite: the actions put names the offending dataset and the
    /// type it ingests, while the items and users puts state the field-level refusal of the
    /// input member.
    fn type_mismatch_message(&self, dataset_arn: &str) -> String {
        match self.kind {
            MetadataKind::Actions => format!("{dataset_arn} is not a valid ACTIONS dataset."),
            MetadataKind::Items | MetadataKind::Users => INVALID_DATASET_ARN.to_string(),
        }
    }
}

/// What a metadata put answers for a `datasetArn` that resolves to no dataset: the input
/// member's name prefixed with `Invalid `, with nothing from the request in it.
const INVALID_DATASET_ARN: &str = "Invalid datasetArn";

/// A `properties` map that is a JSON object and names no column of a dataset registered
/// without a schema, so a record carrying it is judged only by the questions a row is about.
const ORDINARY_PROPERTIES: &str = r#"{"numberOfRatings":"12"}"#;

/// A Personalize dataset ARN naming `segment` as its type: the resource of a dataset ARN is
/// `dataset/<dataset group name>/<DATASET_TYPE>`.
fn dataset_arn(partition: &str, region: &str, account: &str, group: &str, segment: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset/{group}/{segment}")
}

/// The type segments `put` cannot serve: every other published type ([`DatasetType::ALL`],
/// whose doc cites the control plane's documented `datasetType` list) upper- and
/// lower-cased, then segments naming no published type at all — a near miss and a name.
fn segments_the_put_cannot_serve(put: &Put) -> Vec<String> {
    let serves = put.kind.dataset_type();
    let mut segments: Vec<String> = Vec::new();
    for other in DatasetType::ALL.into_iter().filter(|other| *other != serves) {
        segments.push(other.as_str().to_ascii_uppercase());
        segments.push(other.as_str().to_ascii_lowercase());
    }
    segments.push("ITEM".to_string());
    segments.push("my-dataset".to_string());
    segments
}

fn assert_refused(case: &str, reply: &Reply, status: u16, error_type: &str) {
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
}

/// RULE: a `datasetArn` naming a dataset of a type the put does not serve is refused
/// `InvalidInputException` (400) with that operation's wording whether or not the dataset is
/// in use, because no retry changes the type a submitted ARN resolves to.
#[tokio::test]
async fn an_in_use_dataset_of_another_type_is_still_refused_as_an_input_fault() {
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
            for segment in segments_the_put_cannot_serve(put) {
                let group = format!("busy-wrong-{index}-{}-{segment}", put.collection);
                let arn = dataset_arn(partition, region, account, &group, &segment);
                emulator.seed_dataset(&arn, true);

                let case = format!("{} into an IN-USE {segment:?} dataset {arn:?}", put.route);
                let reply = emulator.post(put.route, &put.body(&arn, "record-1")).await;
                assert_refused(&case, &reply, 400, "InvalidInputException");
                let expected = put.type_mismatch_message(&arn);
                assert_eq!(
                    reply.message(),
                    expected,
                    "case {case:?}: expected the message {expected:?}, got {:?}",
                    reply.message()
                );
                assert_eq!(
                    emulator.stored_ids(&arn, put.kind),
                    Vec::<String>::new(),
                    "case {case:?}: a refused put must store nothing, got {:?}",
                    emulator.stored_ids(&arn, put.kind)
                );
            }
        }
    }
}

/// RULE, from the other side: the busy state is still answered for the one dataset the put
/// could otherwise serve, so reaching the type fault first takes nothing away from the
/// modelled `ResourceInUseException` (409).
#[tokio::test]
async fn an_in_use_dataset_of_the_matching_type_still_answers_the_modelled_in_use_error() {
    let emulator = Emulator::new();

    for put in &PUTS {
        let arn = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("busy-own-{}", put.collection),
            &put.own_segment(),
        );
        emulator.seed_dataset(&arn, true);

        let case = format!("{} into an in-use dataset of its own type", put.route);
        let reply = emulator.post(put.route, &put.body(&arn, "record-1")).await;
        assert_refused(&case, &reply, 409, "ResourceInUseException");
        assert_eq!(
            emulator.stored_ids(&arn, put.kind),
            Vec::<String>::new(),
            "case {case:?}: a refused put must store nothing, got {:?}",
            emulator.stored_ids(&arn, put.kind)
        );
    }
}

/// RULE: the other two answers the same `datasetArn` can earn are unchanged by the order —
/// an ARN resolving to no dataset is the field-level refusal of the member, and a dataset of
/// the matching type that is not busy takes the records.
#[tokio::test]
async fn an_unresolvable_arn_and_a_ready_dataset_answer_as_before() {
    let emulator = Emulator::new();

    for put in &PUTS {
        let absent = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("never-registered-{}", put.collection),
            &put.own_segment(),
        );
        let case = format!("{} into an unregistered dataset", put.route);
        let reply = emulator
            .post(put.route, &put.body(&absent, "record-1"))
            .await;
        assert_refused(&case, &reply, 400, "InvalidInputException");
        assert_eq!(
            reply.message(),
            INVALID_DATASET_ARN,
            "case {case:?}: expected the message {INVALID_DATASET_ARN:?}, got {:?}",
            reply.message()
        );

        let ready = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("ready-{}", put.collection),
            &put.own_segment(),
        );
        emulator.seed_dataset(&ready, false);
        let case = format!("{} into a ready dataset of its own type", put.route);
        let reply = emulator.post(put.route, &put.body(&ready, "record-1")).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} / {:?} {:?}",
            reply.status, reply.error_type, reply.body
        );
        assert_eq!(
            emulator.stored_ids(&ready, put.kind),
            vec!["record-1".to_string()],
            "case {case:?}: expected exactly the record it carried, got {:?}",
            emulator.stored_ids(&ready, put.kind)
        );
    }
}

/// The state a row's `datasetArn` is in while the records it carries are judged — every
/// answer a metadata put's target can earn, so a row can ask the record question against
/// each of them.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// Nothing is registered for the ARN at all.
    Unregistered,
    /// A dataset of a published type this put does not serve. The ARN itself NAMES that
    /// type, which is the one question asked before the records.
    AnotherType,
    /// A dataset of the put's own type, marked in use by whoever holds it.
    OwnTypeInUse,
    /// A dataset of the put's own type, ready to take records.
    OwnTypeReady,
}

const TARGETS: [Target; 4] = [
    Target::Unregistered,
    Target::AnotherType,
    Target::OwnTypeInUse,
    Target::OwnTypeReady,
];

impl Target {
    /// Put the store into this state for `put` and answer the ARN a row addresses it by.
    fn seed(self, emulator: &Emulator, put: &Put, group: &str) -> String {
        let segment = match self {
            Target::AnotherType => segments_the_put_cannot_serve(put)
                .into_iter()
                .next()
                .expect("every put has a type it does not serve"),
            _ => put.own_segment(),
        };
        let arn = dataset_arn("aws", "us-east-1", "123456789012", group, &segment);
        match self {
            Target::Unregistered => {}
            Target::AnotherType | Target::OwnTypeReady => emulator.seed_dataset(&arn, false),
            Target::OwnTypeInUse => emulator.seed_dataset(&arn, true),
        }
        arn
    }
}

/// RULE: a metadata put judges the records it was handed BEFORE it resolves its
/// `datasetArn` against this store, so a batch holding a record that carries no
/// `properties` map is refused `InvalidInputException` (400) with the record-level sentence
/// of the operation that carried it — whatever the ARN resolves to, and whatever state that
/// dataset is in — and none of the batch is stored. The one question asked ahead of the
/// records is the one the submitted ARN answers by itself: an ARN naming a dataset of a type
/// the put cannot serve is refused for the ARN, since no record could make that call
/// servable.
///
/// The rows are a table: every operation, against every state its target can be in, with the
/// batch's size and the position of the record missing its map varied, since neither is what
/// the rule turns on.
#[tokio::test]
async fn a_record_carrying_no_properties_is_refused_before_the_dataset_arn_is_resolved() {
    // (batch size, the index of the one record carrying no `properties`). `UserList` /
    // `ItemList` / `ActionList` are @length 1..10, so ten is a full batch.
    let shapes: [(usize, usize); 5] = [(1, 0), (2, 0), (2, 1), (3, 1), (10, 9)];
    let emulator = Emulator::new();

    for put in &PUTS {
        for target in TARGETS {
            for (size, without) in shapes {
                let group = format!("no-properties-{:?}-{size}-{without}", target)
                    .to_ascii_lowercase()
                    + "-"
                    + put.collection;
                let arn = target.seed(&emulator, put, &group);

                let case = format!(
                    "{} with record {without} of {size} carrying no properties, against a \
                     {target:?} dataset",
                    put.route
                );
                let reply = emulator
                    .post(put.route, &put.batch_body(&arn, size, without))
                    .await;
                assert_refused(&case, &reply, 400, "InvalidInputException");
                // The ARN names a type this put cannot serve in exactly one of these rows,
                // and that question is asked before the records.
                let expected = match target {
                    Target::AnotherType => put.type_mismatch_message(&arn),
                    _ => put.missing_properties_message(),
                };
                assert_eq!(
                    reply.message(),
                    expected,
                    "case {case:?}: expected the message {expected:?}, got {:?}",
                    reply.message()
                );
                assert_eq!(
                    emulator.stored_ids(&arn, put.kind),
                    Vec::<String>::new(),
                    "case {case:?}: a refused put must store nothing, got {:?}",
                    emulator.stored_ids(&arn, put.kind)
                );
            }
        }
    }
}

/// RULE, from the other side: once every record of the batch carries its map, the SAME
/// request earns the answer its target is owed — the field-level refusal of an ARN that
/// resolves to nothing, the type-mismatch refusal of a dataset of another type, 409 for an
/// in-use dataset of its own type, and 200 with the batch stored for a ready one — so
/// judging the records first takes none of those answers away.
#[tokio::test]
async fn a_batch_whose_records_all_carry_properties_earns_the_answer_of_its_target() {
    let emulator = Emulator::new();

    for put in &PUTS {
        for target in TARGETS {
            let group =
                format!("with-properties-{target:?}-{}", put.collection).to_ascii_lowercase();
            let arn = target.seed(&emulator, put, &group);
            let case = format!("{} into a {target:?} dataset", put.route);
            // A batch of two, both carrying a map: `batch_body` leaves out the record at
            // `without`, and no record of this batch is at index two.
            let reply = emulator.post(put.route, &put.batch_body(&arn, 2, 2)).await;

            let stored = emulator.stored_ids(&arn, put.kind);
            match target {
                Target::Unregistered => {
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    assert_eq!(
                        reply.message(),
                        INVALID_DATASET_ARN,
                        "case {case:?}: expected the message {INVALID_DATASET_ARN:?}, got {:?}",
                        reply.message()
                    );
                }
                Target::AnotherType => {
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    let expected = put.type_mismatch_message(&arn);
                    assert_eq!(
                        reply.message(),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        reply.message()
                    );
                }
                Target::OwnTypeInUse => {
                    assert_refused(&case, &reply, 409, "ResourceInUseException");
                }
                Target::OwnTypeReady => {
                    assert_eq!(
                        reply.status, 200,
                        "case {case:?}: expected HTTP 200, got {} / {:?} {:?}",
                        reply.status, reply.error_type, reply.body
                    );
                    assert_eq!(
                        stored,
                        vec!["record-0".to_string(), "record-1".to_string()],
                        "case {case:?}: expected both records it carried, got {stored:?}"
                    );
                    continue;
                }
            }
            assert_eq!(
                stored,
                Vec::<String>::new(),
                "case {case:?}: a refused put must store nothing, got {stored:?}"
            );
        }
    }
}

/// RULE, the sharp end of asking the ARN's own question first: an ARN naming a type the put
/// does not serve earns the type refusal even when NO dataset is registered for it, because
/// the type is in the string the caller submitted and no reading of this store changes it.
///
/// The rows span every segment the put cannot serve — each other published type in both
/// casings, plus segments naming no published type at all — and the records carry their
/// maps, so nothing but the ARN can be what is refused.
#[tokio::test]
async fn an_unregistered_arn_of_another_type_is_refused_for_the_type_it_names() {
    let emulator = Emulator::new();

    for put in &PUTS {
        for segment in segments_the_put_cannot_serve(put) {
            let group = format!("unregistered-wrong-{}-{segment}", put.collection);
            let arn = dataset_arn("aws", "us-east-1", "123456789012", &group, &segment);

            let case = format!("{} into an UNREGISTERED {segment:?} dataset {arn:?}", put.route);
            let reply = emulator.post(put.route, &put.body(&arn, "record-1")).await;
            assert_refused(&case, &reply, 400, "InvalidInputException");
            let expected = put.type_mismatch_message(&arn);
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                reply.message()
            );
            assert_eq!(
                emulator.stored_ids(&arn, put.kind),
                Vec::<String>::new(),
                "case {case:?}: a refused put must store nothing, got {:?}",
                emulator.stored_ids(&arn, put.kind)
            );
        }
    }
}
