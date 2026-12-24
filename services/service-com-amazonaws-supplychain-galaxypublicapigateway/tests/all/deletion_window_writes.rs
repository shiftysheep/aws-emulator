// SPDX-License-Identifier: CC0-1.0

//! What this service does with a WRITE addressed to an instance whose deletion has already
//! been accepted, driven end to end over the wire (restJson1 through the same
//! `MultiServiceRouter` the emulator's front door uses), so every assertion is about what a
//! client observes.
//!
//! RULE under test: an accepted deletion does not remove an instance, it owes its removal —
//! the record, and everything addressed by it, leaves the store when the deletion settles.
//! So from the instant the deletion is accepted every call that would WRITE state addressed
//! by that instance is refused by the instance's state machine, `ValidationException` (HTTP
//! 400) carrying the one sentence this service states for a call asking to mutate an
//! instance that is not `Active`, and nothing is written — rather than served with a success
//! the clock then throws away, which is the defect these cases pin. READS are not gated on
//! it: the instance and the resources addressed by it stay readable throughout the window,
//! which is what makes `Deleting` an observable state at all.
//!
//! The table spans what the rule generalises over — WHICH write the call is: the create, the
//! update and the delete of each kind of resource an instance holds (namespace, dataset,
//! flow), the event send, and the tag write and tag removal in both ARN forms a tagging call
//! addresses (the instance itself, and a resource inside it). Each row is one such write;
//! the recorded report's namespace create is one of them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and so the Region every ARN they address
/// carries.
const REGION: &str = "us-east-1";

/// The canonical account id every ARN this emulator mints carries
/// (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// How this service refuses a call that asks to mutate an instance which is not in `Active`,
/// written out HERE rather than read from the crate: the wording is the requirement, so a
/// drift in the constant the handlers answer from fails this suite instead of travelling
/// with it.
const NOT_ACTIVE_SENTENCE: &str = "Instance must be in Active state to perform this operation.";

/// The modelled `InstanceState` an accepted deletion moves an instance to.
const STATE_DELETING: &str = "Deleting";

/// The modelled `InstanceState` an instance's initialization ends in.
const STATE_ACTIVE: &str = "Active";

/// The namespace, dataset and flow a row's update or delete addresses: created while the
/// instance is still `Active`, so what the deletion window decides is the WRITE and never
/// whether the resource is there.
const SEEDED_NAMESPACE: &str = "orders";
const SEEDED_DATASET: &str = "shipments";
const SEEDED_FLOW: &str = "flow-one";

/// The namespace, dataset and flow a row's CREATE names: never created, so a create the gate
/// let through would be visible as a new record and a delete of it would take one away.
const FRESH_NAMESPACE: &str = "returns";
const FRESH_DATASET: &str = "returns_log";
const FRESH_FLOW: &str = "flow-two";

/// The description every seeded resource carries, and the one a row's update would replace
/// it with: a served update would be visible as the second value.
const SEEDED_DESCRIPTION: &str = "seeded while the instance was Active";
const WINDOW_DESCRIPTION: &str = "written after the deletion was accepted";

/// The tag every seeded resource carries, and the value a row's tag write would replace it
/// with — the key a row's tag removal names.
const TAG_KEY: &str = "gate";
const SEEDED_TAG: &str = "seeded";
const WINDOW_TAG: &str = "rewritten";

/// The bucket the seeded flow writes to, and the one a row's update would point it at.
const SEEDED_TARGET_BUCKET: &str = "supply-exports";
const WINDOW_TARGET_BUCKET: &str = "window-exports";

/// How long a poll loop waits for the condition it is about before giving up, and how long it
/// waits between looks.
///
/// Generous on purpose: each loop ends as soon as its condition holds, so the deadline is
/// only there to end a case that can never satisfy it and never a budget the host has to
/// beat.
const POLL_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How a namespace call refuses a name the addressed instance's data lake holds none under,
/// written out here for the same reason as [`NOT_ACTIVE_SENTENCE`].
fn namespace_not_found_sentence(name: &str) -> String {
    format!("Namespace {name} not exist")
}

/// How the gateway refuses an instance-scoped call whose `instanceId` names no instance of
/// the calling account — the answer every call addressed to the instance gets once its
/// deletion has settled.
fn instance_authorization_failure(instance_id: &str) -> String {
    format!(
        "Authorization Failed (Public). The instanceId {instance_id} does not exist, or does \
         not belong to the account {ACCOUNT}"
    )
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

    /// An instance of this account in `Active` — created and then waited for, because what
    /// each case is about is the state an accepted DELETION moves it to.
    async fn given_active_instance(&self, case: &str) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        let instance_id = body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateInstance carried no instanceId: {body}"))
            .to_string();

        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, body) = self.get_instance(&instance_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetInstance expected 200, got {status} with {body}"
            );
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

    /// `GetInstance`.
    async fn get_instance(&self, instance_id: &str) -> (u16, Value) {
        self.send("GET", &format!("/api/instance/{instance_id}"), None)
            .await
    }

    /// The resources a row's update, delete or tag write addresses, created while the
    /// instance is still `Active`: a namespace carrying a tag, a dataset inside it, and a
    /// flow — plus a tag on the instance itself.
    async fn seed_resources(&self, case: &str, instance_id: &str) {
        self.expect_served(
            case,
            "CreateDataLakeNamespace",
            "PUT",
            &namespace_path(instance_id, SEEDED_NAMESPACE),
            Some(json!({
                "description": SEEDED_DESCRIPTION,
                "tags": { TAG_KEY: SEEDED_TAG },
            })),
        )
        .await;
        self.expect_served(
            case,
            "CreateDataLakeDataset",
            "PUT",
            &dataset_path(instance_id, SEEDED_NAMESPACE, SEEDED_DATASET),
            Some(json!({ "description": SEEDED_DESCRIPTION, "schema": minimal_schema() })),
        )
        .await;
        self.expect_served(
            case,
            "CreateDataIntegrationFlow",
            "PUT",
            &flow_path(instance_id, SEEDED_FLOW),
            Some(minimal_flow_request(SEEDED_TARGET_BUCKET)),
        )
        .await;
        self.expect_served(
            case,
            "TagResource",
            "POST",
            &tags_path(&instance_arn(instance_id)),
            Some(json!({ "tags": { TAG_KEY: SEEDED_TAG } })),
        )
        .await;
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

    /// Accept a deletion of `instance_id` and assert the instance reports `Deleting`: every
    /// row's write is issued into the window this opens.
    async fn accept_deletion(&self, case: &str, instance_id: &str) {
        let (status, body) = self
            .send("DELETE", &format!("/api/instance/{instance_id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteInstance expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["instance"]["state"].as_str(),
            Some(STATE_DELETING),
            "case {case:?}: the accepted deletion must report the instance Deleting, got {body}"
        );
    }

    /// Look again until the deletion of `instance_id` has SETTLED — until `GetInstance`
    /// answers 404 — or until [`POLL_DEADLINE`].
    ///
    /// The removal is the clock's work, materialised by whichever CALL next observes the
    /// store, which is why each look is a request rather than a peek at the store.
    async fn wait_until_deleted(&self, case: &str, instance_id: &str) {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, body) = self.get_instance(instance_id).await;
            if status == 404 {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the deletion never settled; GetInstance still answers {status} \
                 with {body}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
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
/// `@httpLabel`, so the `:` and `/` of an ARN travel as `%3A` and `%2F` and the whole ARN
/// stays one segment.
fn tags_path(resource_arn: &str) -> String {
    let encoded = resource_arn
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F");
    format!("/api/tags/{encoded}")
}

/// The ARN of one instance, as this service mints it.
fn instance_arn(instance_id: &str) -> String {
    format!("arn:aws:scn:{REGION}:{ACCOUNT}:instance/{instance_id}")
}

/// The ARN of one data lake namespace: the instance's resource portion extended along the
/// path segments the namespace operations' URIs use.
fn namespace_arn(instance_id: &str, name: &str) -> String {
    format!("{}/namespaces/{name}", instance_arn(instance_id))
}

/// The smallest dataset schema the service admits.
fn minimal_schema() -> Value {
    json!({
        "name": "Shipment",
        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
    })
}

/// The smallest flow definition the model admits, writing to `target_bucket`: one S3 source,
/// no transformation, an S3 target.
fn minimal_flow_request(target_bucket: &str) -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "orders",
            "s3Source": { "bucketName": "supply-landing", "prefix": "orders/" },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": target_bucket, "prefix": "orders/" },
        },
    })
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

/// One WRITE addressed to an instance: the call a row issues.
struct Write {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
}

/// Every write of this service's instance-scoped surface, addressed to `instance_id`.
///
/// Each one either adds, changes or removes state addressed by the instance: the create, the
/// update and the delete of a namespace, of a dataset and of a flow, the event send, and the
/// two tagging calls in both ARN forms. Ordered so that the control case — the same rows
/// against an `Active` instance — can run them one after another: a row's delete follows the
/// create of what it removes.
fn writes(instance_id: &str) -> Vec<Write> {
    vec![
        Write {
            case: "a namespace create",
            method: "PUT",
            path: namespace_path(instance_id, FRESH_NAMESPACE),
            body: Some(json!({ "description": WINDOW_DESCRIPTION })),
        },
        Write {
            case: "a namespace update",
            method: "PATCH",
            path: namespace_path(instance_id, SEEDED_NAMESPACE),
            body: Some(json!({ "description": WINDOW_DESCRIPTION })),
        },
        Write {
            case: "a namespace delete",
            method: "DELETE",
            path: namespace_path(instance_id, FRESH_NAMESPACE),
            body: None,
        },
        Write {
            case: "a dataset create",
            method: "PUT",
            path: dataset_path(instance_id, SEEDED_NAMESPACE, FRESH_DATASET),
            body: Some(json!({ "description": WINDOW_DESCRIPTION, "schema": minimal_schema() })),
        },
        Write {
            case: "a dataset update",
            method: "PATCH",
            path: dataset_path(instance_id, SEEDED_NAMESPACE, SEEDED_DATASET),
            body: Some(json!({ "description": WINDOW_DESCRIPTION })),
        },
        Write {
            case: "a dataset delete",
            method: "DELETE",
            path: dataset_path(instance_id, SEEDED_NAMESPACE, FRESH_DATASET),
            body: None,
        },
        Write {
            case: "a flow create",
            method: "PUT",
            path: flow_path(instance_id, FRESH_FLOW),
            body: Some(minimal_flow_request(WINDOW_TARGET_BUCKET)),
        },
        Write {
            case: "a flow update",
            method: "PATCH",
            path: flow_path(instance_id, SEEDED_FLOW),
            body: Some(json!({
                "target": {
                    "targetType": "S3",
                    "s3Target": { "bucketName": WINDOW_TARGET_BUCKET, "prefix": "orders/" },
                },
            })),
        },
        Write {
            case: "a flow delete",
            method: "DELETE",
            path: flow_path(instance_id, FRESH_FLOW),
            body: None,
        },
        Write {
            case: "an event send",
            method: "POST",
            path: events_path(instance_id),
            body: Some(json!({
                "eventType": "scn.data.shipment",
                "eventGroupId": "group-one",
                "data": "{\"id\": \"one\"}",
            })),
        },
        Write {
            case: "a tag write on the instance",
            method: "POST",
            path: tags_path(&instance_arn(instance_id)),
            body: Some(json!({ "tags": { TAG_KEY: WINDOW_TAG } })),
        },
        Write {
            case: "a tag write on a resource inside the instance",
            method: "POST",
            path: tags_path(&namespace_arn(instance_id, SEEDED_NAMESPACE)),
            body: Some(json!({ "tags": { TAG_KEY: WINDOW_TAG } })),
        },
        Write {
            case: "a tag removal on the instance",
            method: "DELETE",
            path: format!("{}?tagKeys={TAG_KEY}", tags_path(&instance_arn(instance_id))),
            body: None,
        },
    ]
}

/// What a READ of the instance's resources must report while its deletion settles: exactly
/// what the seed left, with nothing a refused write would have added, changed or removed.
///
/// Asserted after every row, so each row's refusal is checked to have touched NOTHING —
/// whichever resource it addressed — and the reads that check it are themselves the other
/// half of the rule: they are served throughout the window.
async fn assert_nothing_was_written(emulator: &Emulator, case: &str, instance_id: &str) {
    let namespace = emulator
        .expect_served(
            case,
            "GetDataLakeNamespace",
            "GET",
            &namespace_path(instance_id, SEEDED_NAMESPACE),
            None,
        )
        .await;
    assert_eq!(
        namespace["namespace"]["description"].as_str(),
        Some(SEEDED_DESCRIPTION),
        "case {case:?}: the seeded namespace must keep the description the create stored, got \
         {namespace}"
    );

    let (status, body) = emulator
        .send("GET", &namespace_path(instance_id, FRESH_NAMESPACE), None)
        .await;
    assert_eq!(
        (status, error_message(&body)),
        (404, namespace_not_found_sentence(FRESH_NAMESPACE)),
        "case {case:?}: a refused create must leave the data lake holding no such namespace, got \
         {status} with {body}"
    );

    let dataset = emulator
        .expect_served(
            case,
            "GetDataLakeDataset",
            "GET",
            &dataset_path(instance_id, SEEDED_NAMESPACE, SEEDED_DATASET),
            None,
        )
        .await;
    assert_eq!(
        dataset["dataset"]["description"].as_str(),
        Some(SEEDED_DESCRIPTION),
        "case {case:?}: the seeded dataset must keep the description the create stored, got \
         {dataset}"
    );

    let (status, body) = emulator
        .send(
            "GET",
            &dataset_path(instance_id, SEEDED_NAMESPACE, FRESH_DATASET),
            None,
        )
        .await;
    assert_eq!(
        status, 404,
        "case {case:?}: a refused create must leave the namespace holding no such dataset, got \
         {status} with {body}"
    );

    let flow = emulator
        .expect_served(
            case,
            "GetDataIntegrationFlow",
            "GET",
            &flow_path(instance_id, SEEDED_FLOW),
            None,
        )
        .await;
    assert_eq!(
        flow["flow"]["target"]["s3Target"]["bucketName"].as_str(),
        Some(SEEDED_TARGET_BUCKET),
        "case {case:?}: the seeded flow must keep the target the create stored, got {flow}"
    );

    let (status, body) = emulator
        .send("GET", &flow_path(instance_id, FRESH_FLOW), None)
        .await;
    assert_eq!(
        status, 404,
        "case {case:?}: a refused create must leave the instance holding no such flow, got \
         {status} with {body}"
    );

    let events = emulator
        .expect_served(
            case,
            "ListDataIntegrationEvents",
            "GET",
            &format!("{}?maxResults=20", events_path(instance_id)),
            None,
        )
        .await;
    assert_eq!(
        events["events"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a refused send must record no event, got {events}"
    );

    for (owner, arn) in [
        ("the instance", instance_arn(instance_id)),
        (
            "the seeded namespace",
            namespace_arn(instance_id, SEEDED_NAMESPACE),
        ),
    ] {
        let tags = emulator
            .expect_served(case, "ListTagsForResource", "GET", &tags_path(&arn), None)
            .await;
        assert_eq!(
            tags["tags"],
            json!({ TAG_KEY: SEEDED_TAG }),
            "case {case:?}: the tags of {owner} must be exactly the ones the seed left, got {tags}"
        );
    }
}

/// An `instanceId` of the modelled `UUID` form, used ONLY to enumerate the rows of
/// [`writes`] before any instance exists: each row is rebuilt for the instance its own case
/// creates, so no call is ever addressed to this id.
const ROW_ENUMERATION_ID: &str = "00000000-0000-4000-8000-000000000000";

/// RULE: every write addressed to an instance whose deletion has been accepted is refused by
/// the instance's state machine — `ValidationException` (400) naming the state requirement —
/// and writes nothing, while a read of the same instance and of the resources addressed by it
/// is still served.
#[tokio::test]
async fn every_write_into_an_accepted_deletion_is_refused_and_writes_nothing() {
    // One instance per row, so what each row observes is its own write and nothing a
    // previous row left behind. The rows are issued into the window the delete opens, and
    // the clock's removal is materialised by a later call rather than by a wait, so each
    // row's sequence is: open the window, write, read everything back.
    let cases: Vec<&'static str> = writes(ROW_ENUMERATION_ID)
        .iter()
        .map(|write| write.case)
        .collect();
    for (index, case) in cases.into_iter().enumerate() {
        let emulator = Emulator::new();
        let instance_id = emulator.given_active_instance(case).await;
        emulator.seed_resources(case, &instance_id).await;
        emulator.accept_deletion(case, &instance_id).await;

        let row = writes(&instance_id)
            .into_iter()
            .nth(index)
            .unwrap_or_else(|| panic!("case {case:?}: the rows are built the same way twice"));
        let (status, answer) = emulator.send(row.method, &row.path, row.body).await;

        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a write into an accepted deletion must be refused by the state gate, \
             got {status} with {answer}"
        );
        assert_eq!(
            error_message(&answer),
            NOT_ACTIVE_SENTENCE,
            "case {case:?}: the refusal must name the state requirement, got {answer}"
        );

        assert_nothing_was_written(&emulator, case, &instance_id).await;
    }
}

/// RULE, the other way round: the very same requests are SERVED while the instance is
/// `Active`, so what refused them above is the instance's state and not anything the request
/// carried.
#[tokio::test]
async fn the_same_writes_are_served_while_the_instance_is_active() {
    let emulator = Emulator::new();
    let case = "while Active";
    let instance_id = emulator.given_active_instance(case).await;
    emulator.seed_resources(case, &instance_id).await;

    for row in writes(&instance_id) {
        let (status, answer) = emulator.send(row.method, &row.path, row.body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {} is served while the instance is Active, got {status} with {answer}",
            row.case
        );
    }
}

/// RULE, as the reported sequence walks it: a namespace create issued inside the deletion
/// window is refused rather than answered 200, nothing is inserted for it, and once the
/// deletion settles every call addressed to the instance is the authorization failure — so no
/// caller is ever told a create succeeded for a record the clock then threw away.
#[tokio::test]
async fn a_create_in_the_window_is_never_a_success_the_clock_undoes() {
    let emulator = Emulator::new();
    let case = "the reported sequence";
    let instance_id = emulator.given_active_instance(case).await;
    emulator.accept_deletion(case, &instance_id).await;

    let (status, body) = emulator
        .send(
            "PUT",
            &namespace_path(&instance_id, FRESH_NAMESPACE),
            Some(json!({ "description": WINDOW_DESCRIPTION })),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: the create must be refused by the state gate, got {status} with {body}"
    );

    // Nothing was inserted: the read of that very name is served — the instance is still
    // addressable — and reports no namespace.
    let (status, body) = emulator
        .send("GET", &namespace_path(&instance_id, FRESH_NAMESPACE), None)
        .await;
    assert_eq!(
        (status, error_message(&body)),
        (404, namespace_not_found_sentence(FRESH_NAMESPACE)),
        "case {case:?}: the refused create must have inserted nothing, got {status} with {body}"
    );

    emulator.wait_until_deleted(case, &instance_id).await;

    let (status, body) = emulator
        .send("GET", &namespace_path(&instance_id, FRESH_NAMESPACE), None)
        .await;
    assert_eq!(
        (status, error_message(&body)),
        (403, instance_authorization_failure(&instance_id)),
        "case {case:?}: once the deletion has settled the instance names nothing of this \
         account, got {status} with {body}"
    );
}
