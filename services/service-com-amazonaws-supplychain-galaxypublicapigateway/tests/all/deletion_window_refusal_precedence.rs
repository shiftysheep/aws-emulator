// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a write is answered with when its request would break a rule the handler can
//! only judge by READING the store, and the instance it is addressed to has already had its
//! deletion accepted — driven end to end over the wire (restJson1 through the same
//! `MultiServiceRouter` the emulator's front door uses), so every assertion is about what a
//! client observes.
//!
//! RULE under test: a write's instance state machine is asked once every value of the request
//! that can be judged WITHOUT reading the store has been judged and BEFORE the handler reads
//! the store for anything the request names — so a write addressed to an instance whose
//! deletion has been accepted is refused with the state requirement
//! (`ValidationException`, HTTP 400), never with a rule whose judgement needed that instance's
//! data lake, and the same request is answered by that store-reading rule while the instance
//! is `Active`. A caller inside the window is told the one thing it could act on — the state
//! of the instance — and not told to correct a value in a request that could not have been
//! served either way.
//!
//! The table spans what the rule generalises over: WHICH write the call is (the create, the
//! update and the delete of a flow, the create and the update of a dataset, the delete of a
//! namespace, the event send, and the tag write and tag removal), and WHICH store-reading rule
//! its body breaks (a deduplication field judged against a dataset's schema at either end of a
//! pipeline, a name already taken, a resource the address does not resolve to, a namespace the
//! data lake does not hold, an event target dataset it does not hold, a tagged resource it does
//! not hold). Each row is refused BOTH ways — by its own rule while the instance is `Active`,
//! by the state machine inside the deletion window — so what each case pins is the ORDER and
//! not merely that something refused.
//!
//! The sibling suites state the neighbouring halves: `deletion_window_writes` that every write
//! issued into that window is refused and writes nothing, and `instance_deletion_window` the
//! window itself. What is stated only here is WHICH of two applicable rules answers.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::ops::types::DATA_INTEGRATION_FLOW_FIELD_PRIORITY_DEDUPE_SORT_ORDER_VALUES;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and so the Region every ARN they address
/// carries.
const REGION: &str = "us-east-1";

/// How this service refuses a call that asks to mutate an instance which is not in `Active`,
/// written out HERE rather than read from the crate: the wording is the requirement, so a
/// drift in the constant the handlers answer from fails this suite instead of travelling with
/// it.
const NOT_ACTIVE_SENTENCE: &str = "Instance must be in Active state to perform this operation.";

/// The modelled `InstanceState` an instance's initialization ends in, and the one an accepted
/// deletion moves it to.
const STATE_ACTIVE: &str = "Active";
const STATE_DELETING: &str = "Deleting";

/// How long a poll loop waits for the condition it is about before giving up, and how long it
/// waits between looks. Generous on purpose: the loop ends as soon as its condition holds, so
/// the deadline only ends a case that can never satisfy it.
const POLL_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace, dataset and flow every row's instance is seeded with, created while that
/// instance is still `Active` so that what a row observes is the WRITE being refused and never
/// whether the resource is there.
const NAMESPACE: &str = "warehouse";
const DATASET: &str = "orders";
const SEEDED_FLOW: &str = "flow-one";

/// The namespace, dataset and flow a row's body names that nothing holds: never created, so
/// the rule that resolves them is one that must read the store.
const FRESH_NAMESPACE: &str = "returns";
const FRESH_DATASET: &str = "returns_log";
const FRESH_FLOW: &str = "flow-two";

/// The primary key [`DATASET`]'s schema declares, and two fields it declares that are not part
/// of it — a deduplication strategy may rank records by the latter and never by the former.
const PRIMARY_KEY: &str = "id";
const PLAIN_FIELDS: [&str; 2] = ["qty", "updated_at"];

/// A field name [`DATASET`]'s schema declares nothing under.
const UNDECLARED_FIELD: &str = "no_such_field";

/// The member path a deduplication refusal names the offending field by, written out here for
/// the same reason as [`NOT_ACTIVE_SENTENCE`] (source:
/// `DataIntegrationFlowFieldPriorityDedupeField$name` — "Must exist in the dataset and not be a
/// primary key").
const DEDUPE_FIELD_MEMBER: &str = "dedupeStrategy.fieldPriority.fields.name";

/// How a flow write refuses a deduplication field the end's dataset declares no field under.
fn unknown_field_sentence(name: &str, dataset_identifier: &str) -> String {
    format!("{DEDUPE_FIELD_MEMBER} {name} does not exist in dataset {dataset_identifier}")
}

/// How a flow write refuses a deduplication field that IS a primary key of the end's dataset.
fn primary_key_field_sentence(name: &str, dataset_identifier: &str) -> String {
    format!("{DEDUPE_FIELD_MEMBER} {name} is a primary key of dataset {dataset_identifier}")
}

/// How this service refuses a call addressed to a namespace its data lake holds none under.
fn namespace_not_found_sentence(name: &str) -> String {
    format!("Namespace {name} not exist")
}

/// How this service refuses a call addressed to a dataset a namespace it holds has none under.
fn dataset_not_found_sentence(name: &str, namespace: &str) -> String {
    format!("Dataset {name} not exist in namespace {namespace}")
}

/// How this service refuses a call addressed to a flow the instance holds none under.
fn flow_not_found_sentence(name: &str, instance_id: &str) -> String {
    format!("Flow {name} does not exist in instance {instance_id}")
}

/// How a flow create refuses a name the addressed instance already holds a flow under.
fn flow_conflict_sentence(name: &str) -> String {
    format!("Flow with flow name: {name} already exists")
}

/// How an event send refuses a `datasetTarget` naming no dataset of the addressed instance's
/// data lake.
fn dataset_target_not_valid_sentence(dataset_identifier: &str) -> String {
    format!("Target dataset resource arn: {dataset_identifier} is not valid")
}

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise operation behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request signed for [`REGION`] and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        // A SigV4 `Authorization` header whose credential scope names this service (`scn`),
        // which is how the router picks the service that claims the request.
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// Send one call and assert it was served, returning its body.
    async fn expect_served(
        &self,
        case: &str,
        operation: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Value {
        let (status, answer) = self.send(method, path, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} expected 200, got {status} with {answer}"
        );
        answer
    }

    /// An instance of this account in `Active` — created and then waited for, because what each
    /// case is about is the state an accepted DELETION moves it to.
    async fn given_active_instance(&self, case: &str) -> String {
        let body = self
            .expect_served(case, "CreateInstance", "POST", "/api/instance", Some(json!({})))
            .await;
        let instance_id = body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateInstance carried no instanceId: {body}"))
            .to_string();

        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let body = self
                .expect_served(
                    case,
                    "GetInstance",
                    "GET",
                    &format!("/api/instance/{instance_id}"),
                    None,
                )
                .await;
            if body["instance"]["state"].as_str() == Some(STATE_ACTIVE) {
                return instance_id;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the instance never became Active, last answer {body}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The namespace, the keyed dataset and the flow a row's body addresses, created while the
    /// instance is still `Active`. Returns the ARN the dataset create reported — the identifier
    /// a flow end and an event target name that dataset by.
    async fn seed_lake(&self, case: &str, instance_id: &str) -> String {
        self.expect_served(
            case,
            "CreateDataLakeNamespace",
            "PUT",
            &namespace_path(instance_id, NAMESPACE),
            Some(json!({})),
        )
        .await;
        let dataset = self
            .expect_served(
                case,
                "CreateDataLakeDataset",
                "PUT",
                &dataset_path(instance_id, NAMESPACE, DATASET),
                Some(json!({ "schema": keyed_schema() })),
            )
            .await;
        let arn = dataset["dataset"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the dataset create carried no arn: {dataset}"))
            .to_string();
        self.expect_served(
            case,
            "CreateDataIntegrationFlow",
            "PUT",
            &flow_path(instance_id, SEEDED_FLOW),
            Some(s3_pipeline()),
        )
        .await;
        arn
    }

    /// Accept a deletion of `instance_id` and assert the instance reports `Deleting`: the row's
    /// write is issued into the window this opens.
    async fn accept_deletion(&self, case: &str, instance_id: &str) {
        let body = self
            .expect_served(
                case,
                "DeleteInstance",
                "DELETE",
                &format!("/api/instance/{instance_id}"),
                None,
            )
            .await;
        assert_eq!(
            body["instance"]["state"].as_str(),
            Some(STATE_DELETING),
            "case {case:?}: the accepted deletion must report the instance Deleting, got {body}"
        );
    }
}

/// The URI the namespace operations are addressed at, as the model's `http` trait spells it.
fn namespace_path(instance_id: &str, name: &str) -> String {
    format!("/api/datalake/instance/{instance_id}/namespaces/{name}")
}

/// The URI the single-dataset operations are addressed at.
fn dataset_path(instance_id: &str, namespace: &str, name: &str) -> String {
    format!("/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}")
}

/// The URI the single-flow operations are addressed at.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// The URI the event operations are addressed at.
fn events_path(instance_id: &str) -> String {
    format!("/api-data/data-integration/instance/{instance_id}/data-integration-events")
}

/// The URI the tagging operations are addressed at. `{resourceArn}` is a non-greedy
/// `@httpLabel`, so the `:` and `/` of an ARN reach the server percent-encoded and the whole ARN
/// stays one segment; the encoding is the maintained `percent-encoding` crate's, over everything
/// outside the alphanumerics, which is what an SDK does to a label.
fn tags_path(resource_arn: &str) -> String {
    format!(
        "/api/tags/{}",
        utf8_percent_encode(resource_arn, NON_ALPHANUMERIC)
    )
}

/// The ARN of one data lake namespace, as this service mints it: the instance's resource
/// portion extended along the path segments the namespace operations' URIs use.
fn namespace_arn(instance_id: &str, name: &str) -> String {
    format!(
        "arn:aws:scn:{REGION}:{}:instance/{instance_id}/namespaces/{name}",
        engine::emulator_account_id()
    )
}

/// The schema of [`DATASET`]: one primary key and the fields a strategy may rank records by.
/// The field types come from the model's own `DataLakeDatasetSchemaFieldType`.
fn keyed_schema() -> Value {
    let mut fields = vec![json!({ "name": PRIMARY_KEY, "type": "STRING", "isRequired": true })];
    fields.extend(
        PLAIN_FIELDS
            .iter()
            .map(|name| json!({ "name": name, "type": "STRING", "isRequired": false })),
    );
    json!({
        "name": "Orders",
        "fields": fields,
        "primaryKeys": [{ "name": PRIMARY_KEY }],
    })
}

/// The dataset-end `options` ranking records by `fields`, each field carrying one of the
/// model's own sort orders (alternating, so no row rides on a single value of that enum).
fn dedupe_options(fields: &[&str]) -> Value {
    let orders = DATA_INTEGRATION_FLOW_FIELD_PRIORITY_DEDUPE_SORT_ORDER_VALUES;
    json!({
        "dedupeRecords": true,
        "dedupeStrategy": {
            "type": "FIELD_PRIORITY",
            "fieldPriority": {
                "fields": fields
                    .iter()
                    .enumerate()
                    .map(|(index, name)| {
                        json!({ "name": name, "sortOrder": orders[index % orders.len()] })
                    })
                    .collect::<Vec<Value>>(),
            },
        },
    })
}

/// A pipeline reading one S3 prefix into another: the seeded flow, and the body of the row
/// whose refusal is about the flow NAME rather than about either end.
fn s3_pipeline() -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "raw",
            "s3Source": { "bucketName": "supply-landing", "prefix": "raw/" },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": "supply-exports", "prefix": "ranked/" },
        },
    })
}

/// An S3 source written into the dataset `identifier` with those deduplication options.
fn dataset_target_pipeline(identifier: &str, fields: &[&str]) -> Value {
    let mut pipeline = s3_pipeline();
    pipeline["target"] = json!({
        "targetType": "DATASET",
        "datasetTarget": {
            "datasetIdentifier": identifier,
            "options": dedupe_options(fields),
        },
    });
    pipeline
}

/// The dataset `identifier` read with those deduplication options, written to S3.
fn dataset_source_pipeline(identifier: &str, fields: &[&str]) -> Value {
    let mut pipeline = s3_pipeline();
    pipeline["sources"] = json!([{
        "sourceType": "DATASET",
        "sourceName": "ranked",
        "datasetSource": {
            "datasetIdentifier": identifier,
            "options": dedupe_options(fields),
        },
    }]);
    pipeline
}

/// The error code a refusal envelope carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal envelope carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// One row: a WRITE whose body also breaks a rule its handler can only judge by reading the
/// store, with the refusal that rule states while the instance is `Active`.
struct Row {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The status, modelled error code and sentence the SAME request is answered with while the
    /// instance is `Active` — the store-reading rule the row's body breaks.
    active_status: u16,
    active_code: &'static str,
    active_message: String,
}

/// The modelled errors a row's own rule is stated with: the 400 a value the service refuses
/// carries, the 404 an address resolving to nothing carries, and the 409 a name already taken
/// carries.
const VALIDATION: &str = "ValidationException";
const NOT_FOUND: &str = "ResourceNotFoundException";
const CONFLICT: &str = "ConflictException";

/// Every row, addressed to `instance_id`, whose lake holds [`NAMESPACE`], the dataset `arn`
/// names and [`SEEDED_FLOW`].
fn rows(instance_id: &str, arn: &str) -> Vec<Row> {
    let absent_dataset = format!("{}/datasets/{FRESH_DATASET}", namespace_arn(instance_id, NAMESPACE));
    vec![
        Row {
            case: "a flow create whose dataset TARGET ranks records by a field that dataset \
                   declares nothing under",
            method: "PUT",
            path: flow_path(instance_id, FRESH_FLOW),
            body: Some(dataset_target_pipeline(arn, &[UNDECLARED_FIELD])),
            active_status: 400,
            active_code: VALIDATION,
            active_message: unknown_field_sentence(UNDECLARED_FIELD, arn),
        },
        Row {
            case: "a flow create whose dataset SOURCE ranks records by that dataset's primary \
                   key",
            method: "PUT",
            path: flow_path(instance_id, FRESH_FLOW),
            body: Some(dataset_source_pipeline(arn, &[PLAIN_FIELDS[0], PRIMARY_KEY])),
            active_status: 400,
            active_code: VALIDATION,
            active_message: primary_key_field_sentence(PRIMARY_KEY, arn),
        },
        Row {
            case: "a flow create for a name this instance already holds a flow under",
            method: "PUT",
            path: flow_path(instance_id, SEEDED_FLOW),
            body: Some(s3_pipeline()),
            active_status: 409,
            active_code: CONFLICT,
            active_message: flow_conflict_sentence(SEEDED_FLOW),
        },
        Row {
            case: "a flow update whose dataset target ranks records by a field that dataset \
                   declares nothing under",
            method: "PATCH",
            path: flow_path(instance_id, SEEDED_FLOW),
            body: Some(json!({
                "target": dataset_target_pipeline(arn, &[UNDECLARED_FIELD])["target"].clone(),
            })),
            active_status: 400,
            active_code: VALIDATION,
            active_message: unknown_field_sentence(UNDECLARED_FIELD, arn),
        },
        Row {
            case: "a flow update of a name this instance holds no flow under",
            method: "PATCH",
            path: flow_path(instance_id, FRESH_FLOW),
            body: Some(json!({ "target": s3_pipeline()["target"].clone() })),
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: flow_not_found_sentence(FRESH_FLOW, instance_id),
        },
        Row {
            case: "a dataset create into a namespace this data lake does not hold",
            method: "PUT",
            path: dataset_path(instance_id, FRESH_NAMESPACE, FRESH_DATASET),
            body: Some(json!({ "schema": keyed_schema() })),
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: namespace_not_found_sentence(FRESH_NAMESPACE),
        },
        Row {
            case: "a dataset update of a name this namespace holds no dataset under",
            method: "PATCH",
            path: dataset_path(instance_id, NAMESPACE, FRESH_DATASET),
            body: Some(json!({ "description": "written inside the window" })),
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: dataset_not_found_sentence(FRESH_DATASET, NAMESPACE),
        },
        Row {
            case: "a namespace delete of a name this data lake does not hold",
            method: "DELETE",
            path: namespace_path(instance_id, FRESH_NAMESPACE),
            body: None,
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: namespace_not_found_sentence(FRESH_NAMESPACE),
        },
        Row {
            case: "a flow delete of a name this instance holds no flow under",
            method: "DELETE",
            path: flow_path(instance_id, FRESH_FLOW),
            body: None,
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: flow_not_found_sentence(FRESH_FLOW, instance_id),
        },
        Row {
            case: "an event send whose target dataset this data lake does not hold",
            method: "POST",
            path: events_path(instance_id),
            body: Some(json!({
                "eventType": "scn.data.dataset",
                "eventGroupId": "group-one",
                "data": "{\"id\": \"one\"}",
                "datasetTarget": {
                    "datasetIdentifier": absent_dataset.clone(),
                    "operationType": "APPEND",
                },
            })),
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: dataset_target_not_valid_sentence(&absent_dataset),
        },
        Row {
            case: "a tag write on a resource this instance does not hold",
            method: "POST",
            path: tags_path(&namespace_arn(instance_id, FRESH_NAMESPACE)),
            body: Some(json!({ "tags": { "gate": "written inside the window" } })),
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: namespace_not_found_sentence(FRESH_NAMESPACE),
        },
        Row {
            case: "a tag removal on a resource this instance does not hold",
            method: "DELETE",
            path: format!(
                "{}?tagKeys=gate",
                tags_path(&namespace_arn(instance_id, FRESH_NAMESPACE))
            ),
            body: None,
            active_status: 404,
            active_code: NOT_FOUND,
            active_message: namespace_not_found_sentence(FRESH_NAMESPACE),
        },
    ]
}

/// An `instanceId` of the modelled `UUID` form, and a dataset ARN inside it, used ONLY to
/// enumerate the rows before any instance exists: every row is rebuilt for the instance its own
/// case creates, so no call is ever addressed to this id.
const ROW_ENUMERATION_ID: &str = "00000000-0000-4000-8000-000000000000";

/// RULE: inside the window an accepted deletion opens, every one of these writes is refused by
/// the instance's state machine — `ValidationException` (400) naming the state requirement —
/// and never by the store-reading rule its body also breaks.
#[tokio::test]
async fn a_store_reading_rule_is_never_what_refuses_a_write_into_an_accepted_deletion() {
    let emulator = Emulator::new();
    let enumeration_arn = format!(
        "{}/datasets/{DATASET}",
        namespace_arn(ROW_ENUMERATION_ID, NAMESPACE)
    );
    let cases: Vec<&'static str> = rows(ROW_ENUMERATION_ID, &enumeration_arn)
        .iter()
        .map(|row| row.case)
        .collect();

    // One instance per row, so each row's write is issued into a window of its own and what it
    // observes is never what a previous row left behind.
    for (index, case) in cases.into_iter().enumerate() {
        let instance_id = emulator.given_active_instance(case).await;
        let arn = emulator.seed_lake(case, &instance_id).await;
        emulator.accept_deletion(case, &instance_id).await;

        let row = rows(&instance_id, &arn)
            .into_iter()
            .nth(index)
            .unwrap_or_else(|| panic!("case {case:?}: the rows are built the same way twice"));
        // The row this iteration asserts about is the row its case names: the table is built
        // once per instance, so the pairing is checked rather than assumed.
        assert_eq!(
            row.case, case,
            "case {case:?}: expected the row at index {index} to be this case, got {:?}",
            row.case
        );
        let (status, answer) = emulator.send(row.method, &row.path, row.body).await;

        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, VALIDATION),
            "case {case:?}: a write into an accepted deletion must be refused by the state gate, \
             got {status} with {answer}"
        );
        assert_eq!(
            error_message(&answer),
            NOT_ACTIVE_SENTENCE,
            "case {case:?}: the refusal must name the state requirement and not the rule the \
             body breaks, got {answer}"
        );
    }
}

/// RULE, the other half: while the instance is `Active` the very same requests are answered by
/// the store-reading rule each body breaks — so what the window changed is WHICH rule decides,
/// and no rule was lost by asking the state machine ahead of it.
#[tokio::test]
async fn the_same_requests_keep_their_own_store_reading_refusal_while_the_instance_is_active() {
    let emulator = Emulator::new();
    let case = "while Active";
    let instance_id = emulator.given_active_instance(case).await;
    let arn = emulator.seed_lake(case, &instance_id).await;

    for row in rows(&instance_id, &arn) {
        let case = row.case;
        let (status, answer) = emulator.send(row.method, &row.path, row.body).await;
        assert_eq!(
            (
                status,
                error_code(&answer).as_str(),
                error_message(&answer).as_str()
            ),
            (
                row.active_status,
                row.active_code,
                row.active_message.as_str()
            ),
            "case {case:?}: expected the store-reading rule's own refusal {} {} {:?}, got \
             {status} with {answer}",
            row.active_status,
            row.active_code,
            row.active_message
        );
        assert_ne!(
            error_message(&answer),
            NOT_ACTIVE_SENTENCE,
            "case {case:?}: an Active instance is never refused the state requirement, got \
             {answer}"
        );
    }
}
