// SPDX-License-Identifier: CC0-1.0

//! The deduplication FIELDS a data-integration flow's dataset end may rank records by,
//! driven over the wire (restJson1, signing name `scn`) through the same
//! `MultiServiceRouter` the emulator's front door uses — so every assertion here is about
//! what a real client observes, not about a handler's internals.
//!
//! THE RULE UNDER TEST: a deduplication field a dataset end's strategy names belongs to the
//! DATASET that end moves, so a flow write is judged against the schema of the dataset the
//! end's identifier resolves to — a name that dataset declares no field under, or one that is
//! part of its primary key, is refused `ValidationException` (HTTP 400) and persists nothing,
//! while a name the dataset declares and does not key by is accepted and read back verbatim.
//! An end whose identifier resolves to no dataset of the addressed instance's data lake has
//! no schema to judge against, so nothing about its field names is refused.
//!
//! SOURCE of the rule: `DataIntegrationFlowFieldPriorityDedupeField$name` — "The name of the
//! deduplication field. Must exist in the dataset and not be a primary key"
//! (`smithy_query(query="shape", shape="DataIntegrationFlowFieldPriorityDedupeField")`).
//!
//! The table spans what the rule generalises over: which end of the pipeline carries the
//! strategy (a dataset source, a dataset target), how many fields it ranks by (one, and the
//! ten its `@length(min: 1, max: 10)` admits), WHERE in that list the offending name sits
//! (only, first, last), which half of the requirement the name breaks (declared by no field,
//! or declared as a primary key), which primary key it is (the first and the last of a
//! multi-key schema), what the dataset declares (several keys, none at all) and whether the
//! lake holds the end's dataset at all (held by this instance, held by another instance's
//! lake, held by nobody). The sort orders come from the model's own
//! `DATA_INTEGRATION_FLOW_FIELD_PRIORITY_DEDUPE_SORT_ORDER_VALUES`, so no row rides on one
//! value of that enum.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::ops::types::DATA_INTEGRATION_FLOW_FIELD_PRIORITY_DEDUPE_SORT_ORDER_VALUES;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The member path a refusal names the offending field by, written out HERE rather than read
/// from the crate: the wording is the requirement, so a drift in the sentence the handler
/// answers from fails this suite instead of travelling with it.
const DEDUPE_FIELD_MEMBER: &str = "dedupeStrategy.fieldPriority.fields.name";

/// How a flow write refuses a deduplication field name the end's dataset declares no field
/// under.
fn unknown_field_sentence(name: &str, dataset_identifier: &str) -> String {
    format!("{DEDUPE_FIELD_MEMBER} {name} does not exist in dataset {dataset_identifier}")
}

/// How a flow write refuses a deduplication field name that IS a primary key of the end's
/// dataset.
fn primary_key_field_sentence(name: &str, dataset_identifier: &str) -> String {
    format!("{DEDUPE_FIELD_MEMBER} {name} is a primary key of dataset {dataset_identifier}")
}

/// The namespace these cases keep their datasets in.
const NAMESPACE: &str = "warehouse";

/// The dataset whose schema declares two primary keys beside the fields a strategy may rank
/// records by.
const KEYED_DATASET: &str = "orders";

/// The dataset whose schema declares NO primary keys at all — the member is optional, so a
/// field of such a dataset can never be one.
const UNKEYED_DATASET: &str = "returns";

/// The primary keys [`KEYED_DATASET`] declares, in the order its schema lists them.
const KEYED_DATASET_PRIMARY_KEYS: [&str; 2] = ["id", "region"];

/// The fields [`KEYED_DATASET`] declares that are NOT primary keys: ten of them, so one row
/// can rank by the modelled maximum of ten deduplication fields.
const KEYED_DATASET_FIELDS: [&str; 10] = [
    "qty",
    "updated_at",
    "note",
    "price",
    "weight",
    "status",
    "origin",
    "carrier",
    "lane",
    "batch",
];

/// A field name no dataset of these cases declares.
const UNDECLARED_FIELD: &str = "no_such_field";

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Keep the test independent of how this process was launched: no authenticator, so a
        // request routes on its credential scope alone.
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

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// `CreateDataLakeNamespace` for [`NAMESPACE`], asserted to succeed.
    async fn given_namespace(&self, instance_id: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{NAMESPACE}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataLakeNamespace expected 200, got {status} with {body}"
        );
    }

    /// `CreateDataLakeDataset` with the schema `schema`, returning the ARN the create
    /// reported — the identifier a flow end names that dataset by.
    async fn given_dataset(&self, instance_id: &str, name: &str, schema: Value) -> String {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{NAMESPACE}/datasets/{name}"
                ),
                Some(json!({ "schema": schema })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataLakeDataset {name} expected 200, got {status} with {body}"
        );
        body.get("dataset")
            .and_then(|dataset| dataset.get("arn"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("the create of {name} carried no dataset arn: {body}"))
            .to_string()
    }

    /// `CreateDataIntegrationFlow` for one (instance, name) pair.
    async fn create_flow(&self, instance_id: &str, name: &str, request: Value) -> (u16, Value) {
        self.send("PUT", &flow_path(instance_id, name), Some(request))
            .await
    }

    /// `UpdateDataIntegrationFlow` for one (instance, name) pair — a PATCH, as the model's
    /// `http` trait binds this operation.
    async fn update_flow(&self, instance_id: &str, name: &str, request: Value) -> (u16, Value) {
        self.send("PATCH", &flow_path(instance_id, name), Some(request))
            .await
    }

    /// `GetDataIntegrationFlow` for one (instance, name) pair.
    async fn get_flow(&self, instance_id: &str, name: &str) -> (u16, Value) {
        self.send("GET", &flow_path(instance_id, name), None).await
    }
}

/// The URI every flow operation is addressed at, as the model's `http` trait spells it.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// The dataset ARN a flow addresses a data-lake dataset by, in `AscResourceArn`'s modelled
/// form — used for the end whose dataset NOBODY holds.
fn dataset_identifier(instance_id: &str, name: &str) -> String {
    format!(
        "arn:aws:scn:{REGION}:{}:instance/{instance_id}/namespaces/{NAMESPACE}/datasets/{name}",
        engine::emulator_account_id()
    )
}

/// The schema of [`KEYED_DATASET`]: two primary keys and ten further fields. The field types
/// come from the model's own `DataLakeDatasetSchemaFieldType`, whose values the crate
/// re-exports as `DATA_LAKE_DATASET_SCHEMA_FIELD_TYPE_VALUES`.
fn keyed_schema() -> Value {
    let mut fields: Vec<Value> = KEYED_DATASET_PRIMARY_KEYS
        .iter()
        .map(|name| json!({ "name": name, "type": "STRING", "isRequired": true }))
        .collect();
    fields.extend(
        KEYED_DATASET_FIELDS
            .iter()
            .map(|name| json!({ "name": name, "type": "STRING", "isRequired": false })),
    );
    json!({
        "name": "Orders",
        "fields": fields,
        "primaryKeys": KEYED_DATASET_PRIMARY_KEYS
            .iter()
            .map(|name| json!({ "name": name }))
            .collect::<Vec<Value>>(),
    })
}

/// The schema of [`UNKEYED_DATASET`]: the same field names, no `primaryKeys` member at all.
fn unkeyed_schema() -> Value {
    json!({
        "name": "Returns",
        "fields": KEYED_DATASET_PRIMARY_KEYS
            .iter()
            .chain(KEYED_DATASET_FIELDS.iter())
            .map(|name| json!({ "name": name, "type": "STRING", "isRequired": false }))
            .collect::<Vec<Value>>(),
    })
}

/// Which end of the pipeline carries the deduplication strategy a row is about.
#[derive(Clone, Copy, Debug)]
enum End {
    Source,
    Target,
}

/// One row: the end carrying the strategy, the dataset that end names, the fields the
/// strategy ranks records by, and the sentence the write is refused with — `None` for a row
/// the write accepts.
struct Row {
    case: &'static str,
    end: End,
    identifier: String,
    fields: Vec<&'static str>,
    expected: Option<String>,
}

/// The `fieldPriority` configuration ranking records by `fields`, each field carrying one of
/// the model's own sort orders (alternating, so no row rides on a single value of that enum).
fn field_priority(fields: &[&str]) -> Value {
    let orders = DATA_INTEGRATION_FLOW_FIELD_PRIORITY_DEDUPE_SORT_ORDER_VALUES;
    Value::Array(
        fields
            .iter()
            .enumerate()
            .map(|(index, name)| {
                json!({ "name": name, "sortOrder": orders[index % orders.len()] })
            })
            .collect(),
    )
}

/// The dataset-end `options` a row submits: deduplication on, by the row's fields.
fn dedupe_options(fields: &[&str]) -> Value {
    json!({
        "dedupeRecords": true,
        "dedupeStrategy": {
            "type": "FIELD_PRIORITY",
            "fieldPriority": { "fields": field_priority(fields) },
        },
    })
}

/// A dataset SOURCE reading `identifier` with those options, written to S3.
fn source_pipeline(identifier: &str, options: Value) -> Value {
    json!({
        "sources": [{
            "sourceType": "DATASET",
            "sourceName": "ranked",
            "datasetSource": { "datasetIdentifier": identifier, "options": options },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": "supply-exports", "prefix": "ranked/" },
        },
    })
}

/// An S3 source written into the dataset `identifier` with those options.
fn target_pipeline(identifier: &str, options: Value) -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "raw",
            "s3Source": { "bucketName": "supply-landing", "prefix": "raw/" },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "DATASET",
            "datasetTarget": { "datasetIdentifier": identifier, "options": options },
        },
    })
}

/// The whole flow write one row submits.
fn flow_request(row: &Row) -> Value {
    let options = dedupe_options(&row.fields);
    match row.end {
        End::Source => source_pipeline(&row.identifier, options),
        End::Target => target_pipeline(&row.identifier, options),
    }
}

/// The `options` a flow read reports for the end `end` of `flow`.
fn stored_options(case: &str, flow: &Value, end: End) -> Value {
    let configuration = match end {
        End::Source => flow
            .get("sources")
            .and_then(|sources| sources.get(0))
            .and_then(|source| source.get("datasetSource")),
        End::Target => flow.get("target").and_then(|target| target.get("datasetTarget")),
    };
    configuration
        .and_then(|configuration| configuration.get("options"))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the flow read carries no {end:?} dataset options: {flow}")
        })
}

/// The `flow` member of a response body.
fn flow_of(case: &str, body: &Value) -> Value {
    body.get("flow")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: response carries no `flow` member: {body}"))
}

/// The `__type` of an error envelope.
fn error_type(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error envelope.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One instance holding both datasets, plus a SECOND instance holding a dataset of the same
/// name in its own lake — the end that resolves to no dataset of the ADDRESSED instance.
async fn given_lake(emulator: &Emulator) -> (String, String, String, String) {
    let instance_id = emulator.given_instance().await;
    emulator.given_namespace(&instance_id).await;
    let keyed = emulator
        .given_dataset(&instance_id, KEYED_DATASET, keyed_schema())
        .await;
    let unkeyed = emulator
        .given_dataset(&instance_id, UNKEYED_DATASET, unkeyed_schema())
        .await;

    let other_instance = emulator.given_instance().await;
    emulator.given_namespace(&other_instance).await;
    let foreign = emulator
        .given_dataset(&other_instance, KEYED_DATASET, keyed_schema())
        .await;

    (instance_id, keyed, unkeyed, foreign)
}

/// The rows every case of both writes is built from.
fn rows(instance_id: &str, keyed: &str, unkeyed: &str, foreign: &str) -> Vec<Row> {
    let first_key = KEYED_DATASET_PRIMARY_KEYS[0];
    let last_key = KEYED_DATASET_PRIMARY_KEYS[KEYED_DATASET_PRIMARY_KEYS.len() - 1];
    let first_field = KEYED_DATASET_FIELDS[0];
    let second_field = KEYED_DATASET_FIELDS[1];

    vec![
        Row {
            case: "a target ranking by one field the dataset declares and does not key by",
            end: End::Target,
            identifier: keyed.to_string(),
            fields: vec![second_field],
            expected: None,
        },
        Row {
            case: "a target ranking by the modelled maximum of ten declared non-key fields",
            end: End::Target,
            identifier: keyed.to_string(),
            fields: KEYED_DATASET_FIELDS.to_vec(),
            expected: None,
        },
        Row {
            case: "a target ranking by a name the dataset declares no field under",
            end: End::Target,
            identifier: keyed.to_string(),
            fields: vec![UNDECLARED_FIELD],
            expected: Some(unknown_field_sentence(UNDECLARED_FIELD, keyed)),
        },
        Row {
            case: "a target ranking by the dataset's first primary key",
            end: End::Target,
            identifier: keyed.to_string(),
            fields: vec![first_key],
            expected: Some(primary_key_field_sentence(first_key, keyed)),
        },
        Row {
            case: "a target whose LAST ranked field is the dataset's last primary key",
            end: End::Target,
            identifier: keyed.to_string(),
            fields: vec![first_field, second_field, last_key],
            expected: Some(primary_key_field_sentence(last_key, keyed)),
        },
        Row {
            case: "a target ranking by an undeclared name ahead of a primary key: the first \
                   offending field is the one reported",
            end: End::Target,
            identifier: keyed.to_string(),
            fields: vec![UNDECLARED_FIELD, first_key],
            expected: Some(unknown_field_sentence(UNDECLARED_FIELD, keyed)),
        },
        Row {
            case: "a source ranking by a name the dataset declares no field under",
            end: End::Source,
            identifier: keyed.to_string(),
            fields: vec![first_field, UNDECLARED_FIELD],
            expected: Some(unknown_field_sentence(UNDECLARED_FIELD, keyed)),
        },
        Row {
            case: "a source ranking by the dataset's last primary key",
            end: End::Source,
            identifier: keyed.to_string(),
            fields: vec![last_key],
            expected: Some(primary_key_field_sentence(last_key, keyed)),
        },
        Row {
            case: "a source ranking by a field of a dataset that declares no primary keys",
            end: End::Source,
            identifier: unkeyed.to_string(),
            fields: vec![first_key, first_field],
            expected: None,
        },
        Row {
            case: "a target ranking by a name no dataset declares, of a dataset the lake does \
                   not hold",
            end: End::Target,
            identifier: dataset_identifier(instance_id, "never_created"),
            fields: vec![UNDECLARED_FIELD],
            expected: None,
        },
        Row {
            case: "a source naming another instance's dataset, which this instance's lake \
                   holds no dataset for",
            end: End::Source,
            identifier: foreign.to_string(),
            fields: vec![UNDECLARED_FIELD],
            expected: None,
        },
    ]
}

/// RULE: a flow CREATE judges each dataset end's deduplication fields against the schema of
/// the dataset that end resolves to — a name the dataset declares no field under, or one that
/// is part of its primary key, is refused with `ValidationException` (400) and persists
/// nothing, while a name it declares and does not key by is stored and read back verbatim.
#[tokio::test]
async fn a_dedupe_field_is_judged_against_the_schema_of_the_dataset_its_end_names() {
    let emulator = Emulator::new();
    let (instance_id, keyed, unkeyed, foreign) = given_lake(&emulator).await;

    for (index, row) in rows(&instance_id, &keyed, &unkeyed, &foreign)
        .iter()
        .enumerate()
    {
        let case = row.case;
        let name = format!("dedupe-create-{index}");
        let request = flow_request(row);
        let (status, body) = emulator
            .create_flow(&instance_id, &name, request.clone())
            .await;

        match &row.expected {
            Some(sentence) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the create to be refused 400, got {status} with \
                     {body}"
                );
                assert!(
                    error_type(&body).contains("ValidationException"),
                    "case {case:?}: expected a ValidationException, got {:?} with {body}",
                    error_type(&body)
                );
                assert_eq!(
                    error_message(&body),
                    *sentence,
                    "case {case:?}: expected the refusal sentence {sentence:?}, got {:?}",
                    error_message(&body)
                );

                // A refused write persists nothing: the name is still one the instance holds
                // no flow under.
                let (read_status, read_body) = emulator.get_flow(&instance_id, &name).await;
                assert_eq!(
                    read_status, 404,
                    "case {case:?}: expected the refused create to have stored no flow, \
                     GetDataIntegrationFlow answered {read_status} with {read_body}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be accepted, got {status} with {body}"
                );

                // ... and what it accepted is what a later read reports.
                let (read_status, read_body) = emulator.get_flow(&instance_id, &name).await;
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: expected the stored flow to be readable, got {read_status} \
                     with {read_body}"
                );
                let flow = flow_of(case, &read_body);
                let stored = stored_options(case, &flow, row.end);
                let submitted = dedupe_options(&row.fields);
                assert_eq!(
                    stored, submitted,
                    "case {case:?}: expected the stored dataset options {submitted}, got {stored}"
                );
            }
        }
    }
}

/// RULE: the UPDATE applies the same judgement over the configuration the flow would end up
/// with — a carried end is judged against the dataset it names, an omitted end keeps the
/// stored configuration it was already accepted with, and a refused update leaves the stored
/// flow exactly as it was.
#[tokio::test]
async fn an_update_judges_its_dedupe_fields_against_the_dataset_it_would_end_up_naming() {
    let emulator = Emulator::new();
    let (instance_id, keyed, unkeyed, foreign) = given_lake(&emulator).await;

    // The flow every row below updates: a valid target strategy, so each refusal has a
    // stored configuration to leave untouched.
    let name = "dedupe-update";
    let accepted_fields = vec![KEYED_DATASET_FIELDS[1]];
    let (status, body) = emulator
        .create_flow(
            &instance_id,
            name,
            target_pipeline(&keyed, dedupe_options(&accepted_fields)),
        )
        .await;
    assert_eq!(
        status, 200,
        "the baseline flow expected 200, got {status} with {body}"
    );
    // What the stored flow carries while no update has been ACCEPTED yet.
    let mut stored_target = dedupe_options(&accepted_fields);

    for row in rows(&instance_id, &keyed, &unkeyed, &foreign).iter() {
        let case = row.case;
        let request = flow_request(row);
        // Only the end the row is about is carried, so the other end is the one the flow
        // would keep.
        let carried = match row.end {
            End::Source => json!({ "sources": request["sources"].clone() }),
            End::Target => json!({ "target": request["target"].clone() }),
        };
        let (status, body) = emulator.update_flow(&instance_id, name, carried).await;

        match &row.expected {
            Some(sentence) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the update to be refused 400, got {status} with \
                     {body}"
                );
                assert!(
                    error_type(&body).contains("ValidationException"),
                    "case {case:?}: expected a ValidationException, got {:?} with {body}",
                    error_type(&body)
                );
                assert_eq!(
                    error_message(&body),
                    *sentence,
                    "case {case:?}: expected the refusal sentence {sentence:?}, got {:?}",
                    error_message(&body)
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be accepted, got {status} with {body}"
                );
                if matches!(row.end, End::Target) {
                    stored_target = dedupe_options(&row.fields);
                }
            }
        }

        // Either way the stored TARGET is the one the last accepted write left: a refused
        // update wrote nothing, and an accepted one that carried only sources asked nothing
        // about the target it kept.
        let (read_status, read_body) = emulator.get_flow(&instance_id, name).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected the flow to stay readable, got {read_status} with \
             {read_body}"
        );
        let flow = flow_of(case, &read_body);
        let stored = stored_options(case, &flow, End::Target);
        assert_eq!(
            stored, stored_target,
            "case {case:?}: expected the stored target options {stored_target}, got {stored}"
        );
    }
}
