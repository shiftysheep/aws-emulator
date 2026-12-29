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
//! flow), the event send, and BOTH tagging calls — the tag write and the tag removal — in
//! every ARN form a tagging call addresses: the instance itself, and each kind of resource
//! inside it (namespace, dataset, flow), which is the other arm of the state gate's ARN
//! resolution, where the instance is read out of the addressed resource's key. Each row is
//! one such write; the recorded report's namespace create is one of them.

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
    /// flow — each left carrying [`TAG_KEY`], as the instance itself is, so a tag removal
    /// a row issues would be observable as the key going away.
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
        for resource in tagged_arns(instance_id) {
            self.expect_served(
                case,
                "TagResource",
                "POST",
                &tags_path(&resource.arn),
                Some(json!({ "tags": { TAG_KEY: SEEDED_TAG } })),
            )
            .await;
        }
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

    /// Send one call issued INSIDE the deletion window, with the answers that say the window
    /// is already GONE separated out from everything a case asserts about.
    ///
    /// The window an accepted deletion opens is bounded — the clock owes the removal — so a
    /// call can land after the deletion has settled, in which case it observed nothing about
    /// the window at all: that is `Err` here, carrying the answer it got so a case that never
    /// manages to observe a window can say what it kept seeing, and the case opens another
    /// window rather than failing on how fast the host ran.
    ///
    /// What tells those apart from a refusal the window itself owes is the INSTANCE's own
    /// answer rather than this call's, because the refusal a settled deletion leaves depends
    /// on which resource the call addressed: the authorization failure for an ARN or label
    /// naming a resource inside the instance, the addressed operation's own not-found for an
    /// ARN naming the instance itself. So a call that was not served is taken as a lost
    /// window only once `GetInstance` reports the record gone (404, what
    /// [`Self::wait_until_deleted`] waits for); while the instance is still there — still
    /// reporting `Deleting` — every answer is the case's to assert about, so a call wrongly
    /// refused inside the window fails the case instead of being issued again.
    async fn in_window(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        instance_id: &str,
    ) -> Result<(u16, Value), (u16, Value)> {
        let (status, answer) = self.send(method, path, body).await;
        if status != 200 && self.get_instance(instance_id).await.0 == 404 {
            return Err((status, answer));
        }
        Ok((status, answer))
    }

    /// One READ the deletion window must SERVE, issued inside it: its body, or the answer
    /// that said the window was already gone ([`Self::in_window`]).
    async fn read_in_window(
        &self,
        case: &str,
        operation: &str,
        path: &str,
        instance_id: &str,
    ) -> Result<Value, (u16, Value)> {
        let (status, body) = self.in_window("GET", path, None, instance_id).await?;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} expected 200, got {status} with {body}"
        );
        Ok(body)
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

/// The URI one tag REMOVAL is addressed at: the tagging URI of `resource_arn` naming
/// [`TAG_KEY`], the key every seeded resource carries, in the `tagKeys` query the model
/// binds `UntagResource`'s key list to.
fn untag_path(resource_arn: &str) -> String {
    format!("{}?tagKeys={TAG_KEY}", tags_path(resource_arn))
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

/// The ARN of one data lake dataset: the namespace's resource portion extended along the
/// path segments the dataset operations' URIs use.
fn dataset_arn(instance_id: &str, namespace: &str, name: &str) -> String {
    format!("{}/datasets/{name}", namespace_arn(instance_id, namespace))
}

/// The ARN of one data-integration flow: the instance's resource portion extended along the
/// path segments the flow operations' URIs use.
fn flow_arn(instance_id: &str, name: &str) -> String {
    format!("{}/data-integration-flows/{name}", instance_arn(instance_id))
}

/// One resource a tagging call of this service addresses in the instance a case created: the
/// instance itself, or one of the resources the seed left inside it.
struct TaggedArn {
    /// What the ARN names, as every assertion about its tags says it.
    owner: &'static str,
    /// What the row writing a tag on it is, named in every assertion that row makes.
    write_case: &'static str,
    /// What the row removing that tag from it is, named the same way.
    removal_case: &'static str,
    /// The ARN itself, as this service mints it.
    arn: String,
}

/// Every ARN form a tagging call of this service addresses, for the instance a case created:
/// the instance itself, and each kind of resource an instance holds — which is the pair of
/// arms the state gate resolves an ARN through, the instance named directly and the instance
/// read out of the addressed resource's key.
///
/// The seed tags every one of them, both tagging rows of the table are built from this one
/// list ([`tagging_writes`]) and so is the assertion about what a refused row left behind
/// ([`assert_nothing_was_written`]) — so the tag write and the tag removal are in the table
/// in exactly the same ARN forms, and neither can end up in it in fewer forms than the other.
fn tagged_arns(instance_id: &str) -> Vec<TaggedArn> {
    vec![
        TaggedArn {
            owner: "the instance",
            write_case: "a tag write on the instance",
            removal_case: "a tag removal on the instance",
            arn: instance_arn(instance_id),
        },
        TaggedArn {
            owner: "the seeded namespace",
            write_case: "a tag write on a namespace inside the instance",
            removal_case: "a tag removal on a namespace inside the instance",
            arn: namespace_arn(instance_id, SEEDED_NAMESPACE),
        },
        TaggedArn {
            owner: "the seeded dataset",
            write_case: "a tag write on a dataset inside the instance",
            removal_case: "a tag removal on a dataset inside the instance",
            arn: dataset_arn(instance_id, SEEDED_NAMESPACE, SEEDED_DATASET),
        },
        TaggedArn {
            owner: "the seeded flow",
            write_case: "a tag write on a flow inside the instance",
            removal_case: "a tag removal on a flow inside the instance",
            arn: flow_arn(instance_id, SEEDED_FLOW),
        },
    ]
}

/// Both tagging calls of this service, in every ARN form one of them addresses: for each
/// resource of [`tagged_arns`], the tag write that would rewrite the tag the seed left on it,
/// and the tag removal that would take that tag off. A row's removal follows the write on the
/// same resource, so the control case can run them one after another.
fn tagging_writes(instance_id: &str) -> Vec<Write> {
    tagged_arns(instance_id)
        .into_iter()
        .flat_map(|resource| {
            [
                Write {
                    case: resource.write_case,
                    method: "POST",
                    path: tags_path(&resource.arn),
                    body: Some(json!({ "tags": { TAG_KEY: WINDOW_TAG } })),
                },
                Write {
                    case: resource.removal_case,
                    method: "DELETE",
                    path: untag_path(&resource.arn),
                    body: None,
                },
            ]
        })
        .collect()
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
/// update and the delete of a namespace, of a dataset and of a flow, the event send, and
/// both tagging calls — the tag write and the tag removal — in every ARN form a tagging call
/// addresses: the instance itself, and the namespace, the dataset and the flow inside it.
/// Ordered so that the control case — the same rows against an `Active` instance — can run
/// them one after another: a row's delete follows the create of what it removes, and a row's
/// tag removal follows the tag write on the same resource.
fn writes(instance_id: &str) -> Vec<Write> {
    let mut rows = vec![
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
    ];
    // Both tagging calls, in every ARN form one of them addresses, built from the one list
    // of tagged resources rather than written out per row.
    rows.extend(tagging_writes(instance_id));
    rows
}

/// What a READ of the instance's resources must report while its deletion settles: exactly
/// what the seed left, with nothing a refused write would have added, changed or removed.
///
/// Asserted after every row, so each row's refusal is checked to have touched NOTHING —
/// whichever resource it addressed — and the reads that check it are themselves the other
/// half of the rule: they are served throughout the window.
///
/// `Ok(())` once every read above has been made and has held; `Err`, carrying the answer
/// that said so, when the clock settled the deletion partway through them, so this attempt
/// observed nothing and the case opens another window (see
/// [`every_write_into_an_accepted_deletion_is_refused_and_writes_nothing`]).
async fn observe_nothing_was_written(
    emulator: &Emulator,
    case: &str,
    instance_id: &str,
) -> Result<(), (u16, Value)> {
    let namespace = emulator
        .read_in_window(
            case,
            "GetDataLakeNamespace",
            &namespace_path(instance_id, SEEDED_NAMESPACE),
            instance_id,
        )
        .await?;
    assert_eq!(
        namespace["namespace"]["description"].as_str(),
        Some(SEEDED_DESCRIPTION),
        "case {case:?}: the seeded namespace must keep the description the create stored, got \
         {namespace}"
    );

    let (status, body) = emulator
        .in_window(
            "GET",
            &namespace_path(instance_id, FRESH_NAMESPACE),
            None,
            instance_id,
        )
        .await?;
    assert_eq!(
        (status, error_message(&body)),
        (404, namespace_not_found_sentence(FRESH_NAMESPACE)),
        "case {case:?}: a refused create must leave the data lake holding no such namespace, got \
         {status} with {body}"
    );

    let dataset = emulator
        .read_in_window(
            case,
            "GetDataLakeDataset",
            &dataset_path(instance_id, SEEDED_NAMESPACE, SEEDED_DATASET),
            instance_id,
        )
        .await?;
    assert_eq!(
        dataset["dataset"]["description"].as_str(),
        Some(SEEDED_DESCRIPTION),
        "case {case:?}: the seeded dataset must keep the description the create stored, got \
         {dataset}"
    );

    let (status, body) = emulator
        .in_window(
            "GET",
            &dataset_path(instance_id, SEEDED_NAMESPACE, FRESH_DATASET),
            None,
            instance_id,
        )
        .await?;
    assert_eq!(
        status, 404,
        "case {case:?}: a refused create must leave the namespace holding no such dataset, got \
         {status} with {body}"
    );

    let flow = emulator
        .read_in_window(
            case,
            "GetDataIntegrationFlow",
            &flow_path(instance_id, SEEDED_FLOW),
            instance_id,
        )
        .await?;
    assert_eq!(
        flow["flow"]["target"]["s3Target"]["bucketName"].as_str(),
        Some(SEEDED_TARGET_BUCKET),
        "case {case:?}: the seeded flow must keep the target the create stored, got {flow}"
    );

    let (status, body) = emulator
        .in_window("GET", &flow_path(instance_id, FRESH_FLOW), None, instance_id)
        .await?;
    assert_eq!(
        status, 404,
        "case {case:?}: a refused create must leave the instance holding no such flow, got \
         {status} with {body}"
    );

    let events = emulator
        .read_in_window(
            case,
            "ListDataIntegrationEvents",
            &format!("{}?maxResults=20", events_path(instance_id)),
            instance_id,
        )
        .await?;
    assert_eq!(
        events["events"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a refused send must record no event, got {events}"
    );

    for resource in tagged_arns(instance_id) {
        let owner = resource.owner;
        let tags = emulator
            .read_in_window(
                case,
                "ListTagsForResource",
                &tags_path(&resource.arn),
                instance_id,
            )
            .await?;
        assert_eq!(
            tags["tags"],
            json!({ TAG_KEY: SEEDED_TAG }),
            "case {case:?}: the tags of {owner} must be exactly the ones the seed left, got {tags}"
        );
    }

    Ok(())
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
        // The window an accepted deletion opens is BOUNDED — the clock owes the removal — so
        // an attempt the clock overtook partway through observed nothing about the window at
        // all. Such an attempt is made again on a fresh instance rather than failed, so what
        // the case is about is the refusal inside the window and never how fast the host ran;
        // the deadline is only there to end a case that can never observe one.
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let emulator = Emulator::new();
            let instance_id = emulator.given_active_instance(case).await;
            emulator.seed_resources(case, &instance_id).await;
            emulator.accept_deletion(case, &instance_id).await;

            let row = writes(&instance_id)
                .into_iter()
                .nth(index)
                .unwrap_or_else(|| panic!("case {case:?}: the rows are built the same way twice"));
            let (status, answer) = match emulator
                .in_window(row.method, &row.path, row.body, &instance_id)
                .await
            {
                Ok(observed) => observed,
                Err((status, answer)) => {
                    assert!(
                        Instant::now() < deadline,
                        "case {case:?}: every attempt's deletion settled before the row reached \
                         the window it opened; the last answer was {status} with {answer}"
                    );
                    tokio::time::sleep(POLL_INTERVAL).await;
                    continue;
                }
            };

            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: a write into an accepted deletion must be refused by the state \
                 gate, got {status} with {answer}"
            );
            assert_eq!(
                error_message(&answer),
                NOT_ACTIVE_SENTENCE,
                "case {case:?}: the refusal must name the state requirement, got {answer}"
            );

            match observe_nothing_was_written(&emulator, case, &instance_id).await {
                Ok(()) => break,
                Err((status, answer)) => {
                    assert!(
                        Instant::now() < deadline,
                        "case {case:?}: every attempt's deletion settled before the refused row \
                         could be read back inside the window it opened; the last answer was \
                         {status} with {answer}"
                    );
                    tokio::time::sleep(POLL_INTERVAL).await;
                }
            }
        }
    }
}

/// RULE, the other way round: the very same requests are SERVED while the instance is
/// `Active`, so what refused them above is the instance's state and not anything the request
/// carried — and each of them really writes, which for the tagging rows is visible as the tag
/// the seed left being rewritten and then taken off, in every ARN form the calls address.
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

    // The served removals TOOK the key off, each in its own ARN form: the row that answered
    // 200 changed state, so what refuses the same row inside the deletion window is the
    // instance's state and not a removal that never removes anything.
    for resource in tagged_arns(&instance_id) {
        let owner = resource.owner;
        let tags = emulator
            .expect_served(
                case,
                "ListTagsForResource",
                "GET",
                &tags_path(&resource.arn),
                None,
            )
            .await;
        assert_eq!(
            tags["tags"],
            json!({}),
            "case {case:?}: the served removal must have taken {TAG_KEY} off {owner}, leaving the \
             modelled empty map, got {tags}"
        );
    }
}

/// RULE, as the reported sequence walks it: a namespace create issued inside the deletion
/// window is refused rather than answered 200, nothing is inserted for it, and once the
/// deletion settles every call addressed to the instance is the authorization failure — so no
/// caller is ever told a create succeeded for a record the clock then threw away.
#[tokio::test]
async fn a_create_in_the_window_is_never_a_success_the_clock_undoes() {
    let case = "the reported sequence";
    // As above: an attempt the clock overtook observed nothing about the window, so it is
    // made again on a fresh instance rather than failed.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let emulator = Emulator::new();
        let instance_id = emulator.given_active_instance(case).await;
        emulator.accept_deletion(case, &instance_id).await;

        let (status, body) = match emulator
            .in_window(
                "PUT",
                &namespace_path(&instance_id, FRESH_NAMESPACE),
                Some(json!({ "description": WINDOW_DESCRIPTION })),
                &instance_id,
            )
            .await
        {
            Ok(observed) => observed,
            Err((status, body)) => {
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: every attempt's deletion settled before the create reached \
                     the window it opened; the last answer was {status} with {body}"
                );
                tokio::time::sleep(POLL_INTERVAL).await;
                continue;
            }
        };
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the create must be refused by the state gate, got {status} with {body}"
        );

        // Nothing was inserted: the read of that very name is served — the instance is still
        // addressable — and reports no namespace.
        let (status, body) = match emulator
            .in_window(
                "GET",
                &namespace_path(&instance_id, FRESH_NAMESPACE),
                None,
                &instance_id,
            )
            .await
        {
            Ok(observed) => observed,
            Err((status, body)) => {
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: every attempt's deletion settled before the refused create \
                     could be read back inside the window it opened; the last answer was \
                     {status} with {body}"
                );
                tokio::time::sleep(POLL_INTERVAL).await;
                continue;
            }
        };
        assert_eq!(
            (status, error_message(&body)),
            (404, namespace_not_found_sentence(FRESH_NAMESPACE)),
            "case {case:?}: the refused create must have inserted nothing, got {status} with \
             {body}"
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
        break;
    }
}
