// SPDX-License-Identifier: CC0-1.0

//! End-to-end behaviour of the WRITE a data-integration flow makes into its TARGET, driven over
//! the real wire path: a restJson1 request through the router into the mounted service, with the
//! emulator's own Amazon S3 mounted beside it on the same engine, so every object a case stages
//! is an object a client staged and every object it reads back is one a client reads.
//!
//! RULE under test: a flow is "a data pipeline to ingest data from source systems such as Amazon
//! S3 buckets, to a predefined Amazon Web Services Supply Chain dataset … or a temporary
//! dataset" (`CreateDataIntegrationFlow`), so a run of one that SUCCEEDS has put its data at the
//! flow's target — under `s3://<bucketName>/<prefix>/` for an S3 target, and loaded into the
//! dataset a DATASET target names. A load of records into a data-lake dataset is a change at the
//! data of that dataset, so it begins one run of each flow of that instance reading it, whichever
//! loader made it: two flows chained through one dataset therefore chain.
//!
//! Nothing here seeds the run store or stages an object at a target: every object a case reads
//! back under a target was written by the service itself, and every run it asserts was begun by
//! the service itself.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for, and the one the object store is addressed at.
const REGION: &str = "us-east-1";

/// The bucket the cases stage their sources in and read their targets back from.
const BUCKET: &str = "supply-landing";

/// How long a case waits for the pipeline to have caught up with what it staged before it gives
/// up.
///
/// Generous: the case looks again until the condition it is waiting for holds, so this bounds
/// only how long a BROKEN emulator is waited for, and nothing here is asserted about how fast
/// the host got there.
const CONVERGE_WITHIN: Duration = Duration::from_secs(60);

/// How long one look waits before the next, so a case that is waiting is not spinning.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The emulator under test: one engine, this service and the object store mounted on it the way
/// the assembled router mounts every service.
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

    /// An Amazon S3 client over this emulator's own in-process callback — the seam the flow
    /// reads its source and writes its target through, so an object staged with this client is
    /// the object a run reads and an object a run wrote is one this client fetches.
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

    /// The staging bucket, through Amazon S3's own `CreateBucket`.
    async fn given_bucket(&self) {
        let created = self.s3().create_bucket().bucket(BUCKET).send().await;
        assert!(
            created.is_ok(),
            "setup: Amazon S3 must create the staging bucket, got {created:?}"
        );
    }

    /// One object at `key` holding `bytes`, through Amazon S3's own `PutObject` — the put the
    /// model names as the trigger for ingestion.
    async fn given_object(&self, key: &str, bytes: &[u8]) {
        let put = self
            .s3()
            .put_object()
            .bucket(BUCKET)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from(bytes.to_vec()))
            .send()
            .await;
        assert!(
            put.is_ok(),
            "setup: Amazon S3 must hold the object {key}, got {put:?}"
        );
    }

    /// `CreateDataLakeNamespace` for `name`, asserted to succeed.
    async fn given_namespace(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{name}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataLakeNamespace expected 200, got {status} with {body}"
        );
    }

    /// `CreateDataLakeDataset`, returning the ARN the create reported — the identifier a flow
    /// end names that dataset by.
    async fn given_dataset(&self, instance_id: &str, namespace: &str, name: &str) -> String {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"
                ),
                Some(json!({
                    "schema": {
                        "name": "OrderSchema",
                        "fields": [
                            { "name": "id", "type": "STRING", "isRequired": true },
                            { "name": "sku", "type": "STRING", "isRequired": false },
                        ],
                        "primaryKeys": [{ "name": "id" }],
                    }
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataLakeDataset expected 200, got {status} with {body}"
        );
        body["dataset"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: the dataset create carried no arn: {body}"))
            .to_string()
    }

    /// `CreateDataIntegrationFlow` for one flow definition, asserted to succeed.
    async fn given_flow(&self, instance_id: &str, name: &str, request: Value) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/data-integration/instance/{instance_id}/data-integration-flows/{name}"
                ),
                Some(request),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// The runs `ListDataIntegrationFlowExecutions` reports for one flow — what a client polling
    /// for its pipeline to have run actually reads.
    async fn listed_runs(&self, instance_id: &str, flow: &str) -> Vec<Value> {
        let (status, body) = self
            .send(
                "GET",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-flows/\
                     {flow}/executions?maxResults=20"
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "ListDataIntegrationFlowExecutions expected 200, got {status} with {body}"
        );
        body["flowExecutions"]
            .as_array()
            .unwrap_or_else(|| panic!("the listing carried no flowExecutions array: {body}"))
            .clone()
    }

    /// The keys Amazon S3 holds under `prefix` of the staging bucket, as a set.
    async fn keys_under(&self, prefix: &str) -> BTreeSet<String> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(BUCKET)
            .prefix(prefix)
            .send()
            .await
            .unwrap_or_else(|error| panic!("Amazon S3 must list {prefix}: {error:?}"));
        listed
            .contents()
            .iter()
            .filter_map(|object| object.key())
            .map(str::to_string)
            .collect()
    }

    /// The bytes Amazon S3 holds at `key` of the staging bucket.
    async fn bytes_at(&self, key: &str) -> Vec<u8> {
        let fetched = self
            .s3()
            .get_object()
            .bucket(BUCKET)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| panic!("Amazon S3 must serve {key}: {error:?}"));
        fetched
            .body
            .collect()
            .await
            .unwrap_or_else(|error| panic!("the object {key} must arrive in full: {error:?}"))
            .to_vec()
    }
}

/// A create request for a flow reading the S3 folder `source_prefix` of the staging bucket and
/// writing the S3 folder `target_prefix` of it, carrying its records through unchanged.
fn s3_to_s3_flow(source_prefix: &str, target_prefix: &str) -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "landing",
            "s3Source": { "bucketName": BUCKET, "prefix": source_prefix },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": BUCKET, "prefix": target_prefix },
        },
    })
}

/// Look again until the keys under `prefix` are exactly `expected`, or [`CONVERGE_WITHIN`]
/// passes — the condition is waited for, never a fixed time.
async fn await_keys_under(
    emulator: &Emulator,
    case: &str,
    prefix: &str,
    expected: &BTreeSet<String>,
) {
    let deadline = Instant::now() + CONVERGE_WITHIN;
    let mut seen = BTreeSet::new();
    while Instant::now() < deadline {
        seen = emulator.keys_under(prefix).await;
        if &seen == expected {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    panic!("case {case:?}: expected {prefix} to hold {expected:?}, got {seen:?}");
}

/// Look again until flow `flow` reports at least `expected` runs, answering them, or
/// [`CONVERGE_WITHIN`] passes.
async fn await_runs(
    emulator: &Emulator,
    case: &str,
    instance_id: &str,
    flow: &str,
    expected: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + CONVERGE_WITHIN;
    let mut runs = Vec::new();
    while Instant::now() < deadline {
        runs = emulator.listed_runs(instance_id, flow).await;
        if runs.len() >= expected {
            return runs;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    panic!("case {case:?}: expected {flow} to report {expected} runs, got {runs:?}");
}

/// Look again until every run of `flow` reports `SUCCEEDED`, or [`CONVERGE_WITHIN`] passes —
/// which is the instant each run's data was owed at the flow's target.
async fn await_succeeded(emulator: &Emulator, case: &str, instance_id: &str, flow: &str) {
    let deadline = Instant::now() + CONVERGE_WITHIN;
    let mut statuses: Vec<String> = Vec::new();
    while Instant::now() < deadline {
        statuses = emulator
            .listed_runs(instance_id, flow)
            .await
            .iter()
            .map(|run| run["status"].as_str().unwrap_or_default().to_string())
            .collect();
        if !statuses.is_empty() && statuses.iter().all(|status| status == "SUCCEEDED") {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    panic!(
        "case {case:?}: expected every run of {flow} to settle on its terminal status, got \
         {statuses:?}"
    );
}

/// The keys `keys` as the set a case expects.
fn expected_set(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// One row of the carried-data table: the case, the folder the flow's source reads, the folder
/// its target writes, the objects staged with the bytes each holds, and the keys the target comes
/// to hold.
type CarriedRow<'a> = (
    &'a str,
    &'a str,
    &'a str,
    &'a [(&'a str, &'a [u8])],
    &'a [&'a str],
);

/// RULE: a run that succeeds has put its data at the flow's target, so an S3 target comes to
/// hold, under the folder its own `prefix` names, the data each run of the flow read — and
/// nothing else.
#[tokio::test]
async fn an_s3_target_comes_to_hold_the_data_each_run_read() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_bucket().await;

    // Rows differ along what the rule generalises over: how each end spells its folder, how many
    // objects the run reads and how deep they sit, what their bytes hold, and which staged
    // objects sit outside the source folder and so reach no target. Each row uses folders of its
    // own, so no row's target is another's source.
    let rows: &[CarriedRow<'_>] = &[
        (
            "one object under plain folders",
            "orders",
            "orders-out",
            &[("orders/2026-01-01.csv", b"id,sku\n1,a\n")],
            &["orders-out/2026-01-01.csv"],
        ),
        (
            "the folders spelled with their delimiters",
            "inbound/",
            "inbound-out/",
            &[("inbound/first.csv", b"id,sku\n2,b\n")],
            &["inbound-out/first.csv"],
        ),
        (
            "two objects under one folder",
            "pairs",
            "pairs-out",
            &[
                ("pairs/a.csv", b"id,sku\n3,c\n"),
                ("pairs/b.csv", b"id,sku\n4,d\n"),
            ],
            &["pairs-out/a.csv", "pairs-out/b.csv"],
        ),
        (
            "an object nested deeper under the source folder",
            "deep",
            "deep-out",
            &[("deep/2026/01/01.json", br#"{"id":"5"}"#)],
            &["deep-out/2026/01/01.json"],
        ),
        (
            "nested folder paths at both ends",
            "raw/orders",
            "curated/orders",
            &[("raw/orders/one.csv", b"id,sku\n6,f\n")],
            &["curated/orders/one.csv"],
        ),
        (
            "an object beside the source folder, which the flow does not read",
            "edge",
            "edge-out",
            &[
                ("edge/under.csv", b"id,sku\n7,g\n"),
                ("edgecase.csv", b"id,sku\n8,h\n"),
            ],
            &["edge-out/under.csv"],
        ),
    ];

    for (index, (case, source_prefix, target_prefix, staged, expected)) in rows.iter().enumerate() {
        for (key, bytes) in *staged {
            emulator.given_object(key, bytes).await;
        }
        let flow = format!("carried-{index}");
        emulator
            .given_flow(&instance_id, &flow, s3_to_s3_flow(source_prefix, target_prefix))
            .await;
        await_keys_under(&emulator, case, target_prefix, &expected_set(expected)).await;

        // The object at the target holds the very bytes the run read: the flow carries its
        // records through, so the data at the target IS the data at the source.
        for target_key in *expected {
            let source_key = staged
                .iter()
                .find(|(key, _)| {
                    target_key.rsplit('/').next() == key.rsplit('/').next()
                })
                .unwrap_or_else(|| panic!("case {case:?}: {target_key} came from some source"));
            let written = emulator.bytes_at(target_key).await;
            assert_eq!(
                written,
                source_key.1.to_vec(),
                "case {case:?}: expected {target_key} to hold the bytes of {}, got {:?}",
                source_key.0,
                String::from_utf8_lossy(&written)
            );
        }

        // ... and every run of the flow has reported its success, which is the instant its data
        // was owed at the target.
        let runs = await_runs(&emulator, case, &instance_id, &flow, expected.len()).await;
        assert_eq!(
            runs.len(),
            expected.len(),
            "case {case:?}: each object the flow read is one run of it, got {runs:?}"
        );
        await_succeeded(&emulator, case, &instance_id, &flow).await;
    }
}

/// RULE: a load of records into a data-lake dataset is a change at the data of that dataset, so
/// it begins one run of each flow of the instance reading it — whichever loader made it, a flow
/// whose target that dataset is included. So a flow chained onto the dataset another flow writes
/// runs whenever that flow does.
#[tokio::test]
async fn a_flow_chained_onto_the_dataset_another_flow_writes_runs_when_it_does() {
    let case = "two flows chained through one dataset";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_bucket().await;
    emulator.given_namespace(&instance_id, "warehouse").await;
    let dataset = emulator
        .given_dataset(&instance_id, "warehouse", "orders")
        .await;

    // The downstream flow first: it reads the dataset, so the records that dataset already holds
    // are the one source change its own write sees, and it begins exactly one run of its own.
    emulator
        .given_flow(
            &instance_id,
            "read-orders",
            json!({
                "sources": [{
                    "sourceType": "DATASET",
                    "sourceName": "orders",
                    "datasetSource": { "datasetIdentifier": dataset },
                }],
                "transformation": { "transformationType": "NONE" },
                "target": {
                    "targetType": "S3",
                    "s3Target": { "bucketName": BUCKET, "prefix": "chained-out" },
                },
            }),
        )
        .await;
    let begun = await_runs(&emulator, case, &instance_id, "read-orders", 1).await;
    assert_eq!(
        begun.len(),
        1,
        "case {case:?}: a flow written over a dataset begins one run over the records it already \
         held, got {begun:?}"
    );

    // ... and the upstream flow, which LOADS that dataset: an object put under its source folder
    // begins its run, and that run's success is a load of the dataset the downstream flow reads.
    emulator
        .given_flow(
            &instance_id,
            "load-orders",
            json!({
                "sources": [{
                    "sourceType": "S3",
                    "sourceName": "landing",
                    "s3Source": { "bucketName": BUCKET, "prefix": "chained-in" },
                }],
                "transformation": { "transformationType": "NONE" },
                "target": {
                    "targetType": "DATASET",
                    "datasetTarget": { "datasetIdentifier": dataset },
                },
            }),
        )
        .await;
    emulator
        .given_object("chained-in/2026-01-01.csv", b"id,sku\n1,a\n")
        .await;
    await_runs(&emulator, case, &instance_id, "load-orders", 1).await;

    // The downstream flow now has a SECOND run: the load its upstream made is a change at the
    // data of its source, exactly as a load a send makes is.
    let chained = await_runs(&emulator, case, &instance_id, "read-orders", 2).await;
    assert_eq!(
        chained.len(),
        2,
        "case {case:?}: the load the upstream flow made begins one further run of the flow \
         reading that dataset, got {chained:?}"
    );
    for run in &chained {
        assert_eq!(
            run["sourceInfo"]["sourceType"].as_str(),
            Some("DATASET"),
            "case {case:?}: a run over the dataset reports the DATASET source type, got {run}"
        );
        assert_eq!(
            run["sourceInfo"]["datasetSource"]["datasetIdentifier"].as_str(),
            Some(dataset.as_str()),
            "case {case:?}: a run over the dataset names the dataset it read, got {run}"
        );
    }

    // A second object is a second change at the upstream's source, so the chain carries again:
    // another run of the upstream, and another of the flow reading what it loaded.
    emulator
        .given_object("chained-in/2026-01-02.csv", b"id,sku\n2,b\n")
        .await;
    await_runs(&emulator, case, &instance_id, "load-orders", 2).await;
    let chained = await_runs(&emulator, case, &instance_id, "read-orders", 3).await;
    assert_eq!(
        chained.len(),
        3,
        "case {case:?}: each load the upstream flow makes begins one further run downstream, got \
         {chained:?}"
    );
}

/// RULE: a flow whose output is not the records its run read writes NOTHING at its S3 target
/// rather than an object whose bytes nothing computed — a flow whose transformation is the `SQL`
/// query its configuration carries publishes that query's RESULT, which this service holds no
/// engine to evaluate, while a flow whose transformation is `NONE` carries its records through
/// and so leaves them at the target.
#[tokio::test]
async fn a_flow_whose_output_is_not_computed_writes_no_object() {
    let case = "a flow declaring a SQL transformation beside one declaring none";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_bucket().await;
    emulator
        .given_object("queried/one.csv", b"id,sku\n1,a\n")
        .await;

    // Both flows read the SAME object, so both runs begin from one listing and are owed their
    // terminal status at one instant: when the carrying flow's target has its object, the
    // querying flow's own round has gone by too.
    emulator
        .given_flow(
            &instance_id,
            "queried",
            json!({
                "sources": [{
                    "sourceType": "S3",
                    "sourceName": "landing",
                    "s3Source": { "bucketName": BUCKET, "prefix": "queried" },
                }],
                "transformation": {
                    "transformationType": "SQL",
                    "sqlTransformation": { "query": "SELECT id FROM landing" },
                },
                "target": {
                    "targetType": "S3",
                    "s3Target": { "bucketName": BUCKET, "prefix": "queried-out" },
                },
            }),
        )
        .await;
    emulator
        .given_flow(&instance_id, "carried", s3_to_s3_flow("queried", "carried-out"))
        .await;

    // The run of each flow is begun, reported, and settled on its terminal status: the object
    // under the source folder is a change at that source whatever the flow does with what it
    // reads, and the instant a run succeeds is the instant its data was owed at its target.
    for flow in ["queried", "carried"] {
        let runs = await_runs(&emulator, case, &instance_id, flow, 1).await;
        assert_eq!(
            runs.len(),
            1,
            "case {case:?}: the object put under the source folder begins the run of {flow}, got \
             {runs:?}"
        );
        await_succeeded(&emulator, case, &instance_id, flow).await;
    }

    // The carrying flow's target holds the records it read ...
    await_keys_under(
        &emulator,
        case,
        "carried-out",
        &expected_set(&["carried-out/one.csv"]),
    )
    .await;

    // ... and the querying flow's holds nothing: a result nothing computed is not written as
    // data. Both runs succeeded before the carrying flow's object appeared, so the instant the
    // querying flow's own write would have been owed has gone by.
    let written = emulator.keys_under("queried-out").await;
    assert!(
        written.is_empty(),
        "case {case:?}: expected no object at the target of the querying flow, got {written:?}"
    );
}
