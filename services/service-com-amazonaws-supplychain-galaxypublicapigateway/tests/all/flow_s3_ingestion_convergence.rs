// SPDX-License-Identifier: CC0-1.0

//! What the ingestion of an S3-sourced data-integration flow SETTLES at once every object
//! under its sources has been read — driven over the wire (restJson1, signing name `scn`)
//! through the same `MultiServiceRouter` the emulator's front door uses, with the emulator's
//! own Amazon S3 mounted beside the service on one engine.
//!
//! RULE under test: each object under a flow's source is read ONCE, so a further listing of
//! an unchanged source begins no run — whatever the per-instance cap on the runs the store
//! REPORTS has since dropped. The two are different things: the run history is a bounded
//! report of the most recent runs, while what a flow has read is what decides whether a
//! source change is owed a run, so a flow whose objects outnumber that cap still converges —
//! every object has exactly one run, the set of runs a client reads stops changing, and a run
//! a client has seen stays readable.
//!
//! The case deliberately stages MORE objects than the instance's run population can hold
//! (six sources, inside the modelled maximum of forty, each holding the most keys one
//! listing round answers), because that is the reach where the report's cap and the read-once
//! invariant meet.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::MAX_FLOW_EXECUTIONS_PER_INSTANCE;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region this case signs for, and the one the object store is addressed at.
const REGION: &str = "us-east-1";

/// The bucket the objects are staged in.
const BUCKET: &str = "supply-churn";

/// The folders the flow's sources read, one source each — six of the forty sources
/// `DataIntegrationFlowSourceList` admits.
const PREFIXES: &[&str] = &["raw/a", "raw/b", "raw/c", "raw/d", "raw/e", "raw/f"];

/// How many objects each folder holds: the most keys one listing round answers for one source
/// (`service_common::ingestion_source::MAX_OBJECTS_PER_ROUND`), so every object staged is one
/// the following is offered on every round.
const OBJECTS_PER_PREFIX: usize = 100;

/// The page size the listing is read in — the maximum this service publishes for
/// `maxResults`, so a whole run population is read in as few calls as the API allows.
const PAGE_SIZE: usize = 20;

/// How long the case waits for the ingestion to settle before it gives up.
///
/// Generous: the case looks again until the runs it reads have stopped changing, so this
/// bounds only how long a BROKEN emulator is waited for, and nothing here is asserted about
/// how fast the host got there.
const SETTLE_WITHIN: Duration = Duration::from_secs(30);

/// How long one look waits before the next, so a case that is waiting is not spinning. Longer
/// than the pause the following keeps between two listings, so consecutive looks straddle
/// rounds of it.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(250);

/// How many consecutive looks must report the same runs for the ingestion to count as
/// settled: enough of them, at [`LOOK_AGAIN_AFTER`] apart, that several rounds of following
/// have been and gone without changing what a client reads.
const UNCHANGED_LOOKS: usize = 4;

/// The emulator under test: one engine, this service and the object store mounted on it the
/// way the assembled router mounts every service.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Pinned off, so the suite is independent of the process-wide switch.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// Send one request to this service and return its HTTP status and JSON body.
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

    /// An Amazon S3 client over this emulator's own in-process callback — the seam the
    /// ingestion lists its sources through, so an object staged with this client is the object
    /// the ingestion comes to read.
    fn s3(&self) -> aws_sdk_s3::Client {
        let callback = smithy_server_runtime::EmbeddedEmulator::from_router(self.router.clone());
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(REGION))
            .endpoint_url(format!("https://s3.{REGION}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_s3::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_s3::Client::from_conf(config)
    }

    /// A live instance of this account, returning its `instanceId`.
    async fn given_instance(&self) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "setup: CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// The staging bucket holding one object at each key of `keys`, through Amazon S3's own
    /// operations.
    async fn given_objects(&self, keys: &BTreeSet<String>) {
        let s3 = self.s3();
        let created = s3.create_bucket().bucket(BUCKET).send().await;
        assert!(
            created.is_ok(),
            "setup: Amazon S3 must create the staging bucket, got {created:?}"
        );
        for key in keys {
            let put = s3
                .put_object()
                .bucket(BUCKET)
                .key(key)
                .body(aws_sdk_s3::primitives::ByteStream::from_static(b"id\n1\n"))
                .send()
                .await;
            assert!(
                put.is_ok(),
                "setup: Amazon S3 must hold the object {key}, got {put:?}"
            );
        }
    }

    /// A flow of `instance_id` reading every folder of [`PREFIXES`], created through
    /// `CreateDataIntegrationFlow`.
    async fn given_flow(&self, instance_id: &str, name: &str) {
        let sources: Vec<Value> = PREFIXES
            .iter()
            .enumerate()
            .map(|(index, prefix)| {
                json!({
                    "sourceType": "S3",
                    "sourceName": format!("landing_{index}"),
                    "s3Source": { "bucketName": BUCKET, "prefix": *prefix },
                })
            })
            .collect();
        let (status, body) = self
            .send(
                "PUT",
                &flow_path(instance_id, name),
                Some(json!({
                    "sources": sources,
                    "transformation": { "transformationType": "NONE" },
                    "target": {
                        "targetType": "S3",
                        "s3Target": { "bucketName": BUCKET, "prefix": "exports" },
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// Every run `ListDataIntegrationFlowExecutions` reports for one flow, as `executionId` ->
    /// the object key that run read, read page by page through the tokens the listing issues.
    async fn listed_runs(&self, instance_id: &str, flow: &str) -> BTreeMap<String, String> {
        let mut runs = BTreeMap::new();
        let mut query = format!("?maxResults={PAGE_SIZE}");
        loop {
            let (status, body) = self
                .send(
                    "GET",
                    &format!(
                        "/api-data/data-integration/instance/{instance_id}/\
                         data-integration-flows/{flow}/executions{query}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "ListDataIntegrationFlowExecutions expected 200, got {status} with {body}"
            );
            let page = body["flowExecutions"]
                .as_array()
                .unwrap_or_else(|| panic!("the listing carried no flowExecutions array: {body}"))
                .clone();
            for run in &page {
                let id = run["executionId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a listed run carried no executionId: {run}"))
                    .to_string();
                let key = run["sourceInfo"]["s3Source"]["key"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a run over an object names its key: {run}"))
                    .to_string();
                runs.insert(id, key);
            }
            match body["nextToken"].as_str() {
                Some(token) => {
                    query = format!("?maxResults={PAGE_SIZE}&nextToken={token}");
                }
                None => return runs,
            }
        }
    }

    /// `GetDataIntegrationFlowExecution` for one run.
    async fn get_run(&self, instance_id: &str, flow: &str, execution_id: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!(
                "/api-data/data-integration/instance/{instance_id}/data-integration-flows/\
                 {flow}/executions/{execution_id}"
            ),
            None,
        )
        .await
    }
}

/// The path a flow write addresses one flow at.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// Every object key the case stages: [`OBJECTS_PER_PREFIX`] under each folder of
/// [`PREFIXES`].
fn staged_keys() -> BTreeSet<String> {
    PREFIXES
        .iter()
        .flat_map(|prefix| {
            (0..OBJECTS_PER_PREFIX).map(move |index| format!("{prefix}/{index:03}.csv"))
        })
        .collect()
}

/// Look again until the runs of `flow` have been the same on [`UNCHANGED_LOOKS`] consecutive
/// looks, and answer them — the condition is waited for, never a fixed time.
async fn await_settled_runs(
    emulator: &Emulator,
    case: &str,
    instance_id: &str,
    flow: &str,
) -> BTreeMap<String, String> {
    let deadline = Instant::now() + SETTLE_WITHIN;
    let mut held: BTreeMap<String, String> = BTreeMap::new();
    let mut unchanged = 0;
    let mut changes = 0;
    while Instant::now() < deadline {
        let seen = emulator.listed_runs(instance_id, flow).await;
        if seen == held && !seen.is_empty() {
            unchanged += 1;
            if unchanged >= UNCHANGED_LOOKS {
                return seen;
            }
        } else {
            if !held.is_empty() {
                changes += 1;
            }
            unchanged = 0;
            held = seen;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    panic!(
        "case {case:?}: expected the runs a client reads to stop changing, but they changed on \
         {changes} further looks; the last look reported {} runs over {} distinct objects",
        held.len(),
        held.values().collect::<BTreeSet<_>>().len()
    );
}

/// RULE: an object a flow has read is data the flow has already read, so a further listing of
/// an unchanged source begins no run — however many of the flow's runs the per-instance cap on
/// the stored population has dropped. The runs a client reads therefore settle, each object
/// has at most one run, and a run a client has read stays readable.
#[tokio::test]
async fn an_ingestion_past_the_run_cap_settles_with_one_run_per_object() {
    let case = "six sources, each holding a full listing round of objects";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let staged = staged_keys();
    assert!(
        staged.len() > MAX_FLOW_EXECUTIONS_PER_INSTANCE,
        "case {case:?}: the case must stage more objects than the stored run population can \
         hold, got {} against {MAX_FLOW_EXECUTIONS_PER_INSTANCE}",
        staged.len()
    );
    emulator.given_objects(&staged).await;
    emulator.given_flow(&instance_id, "churn").await;

    let runs = await_settled_runs(&emulator, case, &instance_id, "churn").await;

    // The stored population is held to its cap, as it is for any run begun at the cap.
    assert_eq!(
        runs.len(),
        MAX_FLOW_EXECUTIONS_PER_INSTANCE,
        "case {case:?}: the stored run population must stand at the cap, got {}",
        runs.len()
    );
    // Each run reports an object that was staged, and no object has more than one run: a
    // second listing of an object already read begins nothing.
    let read: Vec<&String> = runs.values().collect();
    let distinct: BTreeSet<&String> = read.iter().copied().collect();
    assert_eq!(
        distinct.len(),
        read.len(),
        "case {case:?}: each object is read once, so no object may carry two runs, got {} runs \
         over {} distinct objects",
        read.len(),
        distinct.len()
    );
    let unstaged: Vec<&&String> = distinct
        .iter()
        .filter(|key| !staged.contains(**key))
        .collect();
    assert!(
        unstaged.is_empty(),
        "case {case:?}: every run must report an object that was staged, got {unstaged:?}"
    );

    // A run a client has read stays readable: nothing re-begun behind its back has evicted it.
    for (execution_id, key) in &runs {
        let (status, body) = emulator.get_run(&instance_id, "churn", execution_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the settled run {execution_id} over {key} must still be readable, \
             got {status} with {body}"
        );
    }
}
