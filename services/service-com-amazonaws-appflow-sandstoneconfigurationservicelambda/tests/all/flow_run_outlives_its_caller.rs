// SPDX-License-Identifier: CC0-1.0

//! What a flow RUN belongs to: the service, not the call that asked for it.
//!
//! The rule under test: **once `StartFlow` has recorded a run, that run is carried out, reaches
//! a terminal `executionStatus` and registers whatever its definition asks to have registered,
//! whether or not the caller that started it is still waiting for the answer.** A flow run is
//! server-side work — "[f]or on-demand flows, this operation runs the flow immediately"
//! (`smithy_query(query="doc", shape="StartFlow")`) names when the work BEGINS, and
//! `DescribeFlowExecutionRecords` is what reports where it got to — so a client that gives up on
//! the start, or whose request is cut short, still finds the run it was handed in a terminal
//! state, with the data moved and the catalog registered.
//!
//! The rows span what the rule generalises over: the kind of definition the run carries out (a
//! plain Amazon S3 transfer, and one that also registers its output in the Glue Data Catalog)
//! crossed with whether the caller WAITS for `StartFlow` to answer or goes away while it is being
//! served. Amazon AppFlow, Amazon S3 and Amazon Web Services Glue are mounted on ONE shared
//! engine, exactly as the router mounts them, and every call is the request a client sends.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{appflow_bucket_policy, map_task, on_demand_trigger, ACCOUNT};

/// The Region every request here is signed for, and the host each is addressed to.
const REGION: &str = "us-east-1";

/// The database a cataloging row registers into, and the prefix its tables are named with.
const DATABASE: &str = "outliving_catalog_db";
const TABLE_PREFIX: &str = "orders";

/// The records every run here transfers.
const SOURCE_CSV: &str = "order_id,amount\n1,7\n2,9\n";

/// How long a positive expectation keeps looking before giving up, and how long between looks.
///
/// Generous: what is waited on is the CONDITION — a run that has reached a terminal status — and
/// never a span of the clock, so a loaded host takes more looks rather than failing.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// One answer: its status and its body.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Amazon AppFlow, Amazon S3 and the Glue Data Catalog on one shared engine.
fn emulator() -> Arc<MultiServiceRouter> {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: the credential
    // scope is what routes a request to a service here.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        engine,
    ));
    Arc::new(router)
}

/// One request a client sends, on the regional endpoint of `signing_name`.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    target: Option<&str>,
    body: &[u8],
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    if let Some(target) = target {
        request = request.header("x-amz-target", target);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("the test request is well formed"),
        )
        .await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: body.to_vec(),
    }
}

/// One AppFlow operation, by the URI its `@http` trait binds it to.
async fn appflow(router: &MultiServiceRouter, path: &str, body: &Value) -> Answer {
    send(
        router,
        "appflow",
        "POST",
        path,
        None,
        &serde_json::to_vec(body).expect("the request body serializes"),
    )
    .await
}

/// One Glue operation, as its `awsJson1_1` protocol addresses one.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    send(
        router,
        "glue",
        "POST",
        "/",
        Some(&format!("AWSGlue.{operation}")),
        &serde_json::to_vec(body).expect("the request body serializes"),
    )
    .await
}

/// Stand up the buckets a run reads and writes, with the policy AppFlow asks a caller to place
/// on them, the source object the run transfers, and the catalog database a cataloging row
/// registers into.
async fn stand_up(router: &MultiServiceRouter, case: &str, buckets: (&str, &str)) {
    for bucket in [buckets.0, buckets.1] {
        let created = send(router, "s3", "PUT", &format!("/{bucket}"), None, b"").await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateBucket {bucket:?} to succeed, got {} {:?}",
            created.status,
            created.json()
        );
        let policy =
            appflow_bucket_policy(bucket, &["s3:ListBucket", "s3:GetObject", "s3:PutObject"]);
        let applied = send(
            router,
            "s3",
            "PUT",
            &format!("/{bucket}?policy"),
            None,
            policy.to_string().as_bytes(),
        )
        .await;
        assert_eq!(
            applied.status, 204,
            "case {case:?}: expected PutBucketPolicy on {bucket:?} to succeed, got {}",
            applied.status
        );
    }
    let put = send(
        router,
        "s3",
        "PUT",
        &format!("/{}/in/orders.csv", buckets.0),
        None,
        SOURCE_CSV.as_bytes(),
    )
    .await;
    assert!(
        put.is_ok(),
        "case {case:?}: expected the source object to be stored, got {}",
        put.status
    );
    let database = glue(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert!(
        database.is_ok(),
        "case {case:?}: expected CreateDatabase to succeed, got {} {:?}",
        database.status,
        database.json()
    );
}

/// The definition of the flow a row runs: an on-demand Amazon S3 → Amazon S3 transfer, which
/// also registers its output in the Data Catalog when `cataloging` is asked for.
fn flow_definition(flow_name: &str, buckets: (&str, &str), cataloging: bool) -> Value {
    let mut output_format = json!({ "fileType": "CSV" });
    if cataloging {
        output_format["prefixConfig"] = json!({ "pathPrefixHierarchy": ["SCHEMA_VERSION"] });
    }
    let mut definition = json!({
        "flowName": flow_name,
        "triggerConfig": on_demand_trigger(),
        "sourceFlowConfig": {
            "connectorType": "S3",
            "sourceConnectorProperties": {
                "S3": {
                    "bucketName": buckets.0,
                    "bucketPrefix": "in",
                    "s3InputFormatConfig": { "s3InputFileType": "CSV" }
                }
            }
        },
        "destinationFlowConfigList": [{
            "connectorType": "S3",
            "destinationConnectorProperties": {
                "S3": {
                    "bucketName": buckets.1,
                    "bucketPrefix": "out",
                    "s3OutputFormatConfig": output_format
                }
            }
        }],
        "tasks": [map_task("order_id", "id"), map_task("amount", "amount")],
    });
    if cataloging {
        definition["metadataCatalogConfig"] = json!({
            "glueDataCatalog": {
                "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/appflow-catalog"),
                "databaseName": DATABASE,
                "tablePrefix": TABLE_PREFIX
            }
        });
    }
    definition
}

/// Every run of `flow_name` the service reports, newest first.
async fn reported_runs(router: &MultiServiceRouter, case: &str, flow_name: &str) -> Vec<Value> {
    let answered = appflow(
        router,
        "/describe-flow-execution-records",
        &json!({ "flowName": flow_name }),
    )
    .await;
    assert!(
        answered.is_ok(),
        "case {case:?}: expected DescribeFlowExecutionRecords to succeed, got {} {:?}",
        answered.status,
        answered.json()
    );
    answered
        .json()
        .get("flowExecutions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The identifier of the run `flow_name` has recorded, looked for until it is there.
async fn recorded_run(router: &MultiServiceRouter, case: &str, flow_name: &str) -> String {
    let looking_since = Instant::now();
    loop {
        let runs = reported_runs(router, case, flow_name).await;
        if let Some(execution_id) = runs
            .first()
            .and_then(|run| run.get("executionId")?.as_str())
            .map(str::to_string)
        {
            return execution_id;
        }
        assert!(
            looking_since.elapsed() < DEADLINE,
            "case {case:?}: expected a run of {flow_name:?} to be recorded, got {runs:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The record of the run `execution_id`, read again until that run has reached a terminal
/// status.
///
/// Looks again until the CONDITION holds, so nothing here depends on how fast this host runs.
async fn settled_run(
    router: &MultiServiceRouter,
    case: &str,
    flow_name: &str,
    execution_id: &str,
) -> Value {
    let looking_since = Instant::now();
    loop {
        let runs = reported_runs(router, case, flow_name).await;
        let record = runs
            .iter()
            .find(|run| run.get("executionId").and_then(Value::as_str) == Some(execution_id))
            .cloned();
        if let Some(record) = record {
            let status = record
                .get("executionStatus")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if status != "InProgress" && status != "CancelStarted" {
                return record;
            }
        }
        assert!(
            looking_since.elapsed() < DEADLINE,
            "case {case:?}: expected the run {execution_id} of {flow_name:?} to reach a terminal \
             status, got {runs:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The names of the tables the catalog holds in the fixture database.
async fn catalog_tables(router: &MultiServiceRouter, case: &str) -> BTreeSet<String> {
    let answered = glue(router, "GetTables", &json!({ "DatabaseName": DATABASE })).await;
    assert!(
        answered.is_ok(),
        "case {case:?}: expected GetTables to succeed, got {} {:?}",
        answered.status,
        answered.json()
    );
    answered
        .json()
        .get("TableList")
        .and_then(Value::as_array)
        .map(|tables| {
            tables
                .iter()
                .filter_map(|table| Some(table.get("Name")?.as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// One row: the definition the run carries out, and whether the caller waits for `StartFlow`.
struct Row {
    case: &'static str,
    flow_name: &'static str,
    buckets: (&'static str, &'static str),
    cataloging: bool,
    /// Whether the caller waits for the start to be answered, or goes away while it is served.
    caller_waits: bool,
}

/// RULE: a run `StartFlow` recorded is carried out to a terminal status, and registers what its
/// definition asks to have registered, whether or not the caller waits for the start's answer.
#[tokio::test]
async fn a_recorded_run_is_carried_out_whether_or_not_its_caller_waits() {
    let rows = [
        Row {
            case: "a plain transfer whose caller waits",
            flow_name: "outliving-plain-waited",
            buckets: ("outliving-plain-waited-in", "outliving-plain-waited-out"),
            cataloging: false,
            caller_waits: true,
        },
        Row {
            case: "a plain transfer whose caller goes away",
            flow_name: "outliving-plain-abandoned",
            buckets: (
                "outliving-plain-abandoned-in",
                "outliving-plain-abandoned-out",
            ),
            cataloging: false,
            caller_waits: false,
        },
        Row {
            case: "a cataloging transfer whose caller waits",
            flow_name: "outliving-cataloged-waited",
            buckets: (
                "outliving-cataloged-waited-in",
                "outliving-cataloged-waited-out",
            ),
            cataloging: true,
            caller_waits: true,
        },
        Row {
            case: "a cataloging transfer whose caller goes away",
            flow_name: "outliving-cataloged-abandoned",
            buckets: (
                "outliving-cataloged-abandoned-in",
                "outliving-cataloged-abandoned-out",
            ),
            cataloging: true,
            caller_waits: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        stand_up(&router, case, row.buckets).await;
        let created = appflow(
            &router,
            "/create-flow",
            &flow_definition(row.flow_name, row.buckets, row.cataloging),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.json()
        );

        // The start: either waited for, or abandoned as soon as the service has recorded the
        // run — which is the point from which the run is the service's own work.
        let execution_id = if row.caller_waits {
            let started = appflow(
                &router,
                "/start-flow",
                &json!({ "flowName": row.flow_name }),
            )
            .await;
            assert!(
                started.is_ok(),
                "case {case:?}: expected StartFlow to succeed, got {} {:?}",
                started.status,
                started.json()
            );
            let execution_id = started
                .json()
                .get("executionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !execution_id.is_empty(),
                "case {case:?}: expected StartFlow to report the run it started, got {:?}",
                started.json()
            );
            execution_id
        } else {
            let serving = tokio::spawn({
                let router = Arc::clone(&router);
                let flow_name = row.flow_name.to_string();
                async move {
                    appflow(&router, "/start-flow", &json!({ "flowName": flow_name })).await
                }
            });
            let execution_id = recorded_run(&router, case, row.flow_name).await;
            // The caller is gone: nothing of this request is awaited from here on.
            serving.abort();
            execution_id
        };

        let record = settled_run(&router, case, row.flow_name, &execution_id).await;
        assert_eq!(
            record.get("executionStatus").and_then(Value::as_str),
            Some("Successful"),
            "case {case:?}: expected the run {execution_id} to succeed, got {record:?}"
        );
        assert_eq!(
            record
                .get("executionResult")
                .and_then(|result| result.get("recordsProcessed"))
                .and_then(Value::as_i64),
            Some(2),
            "case {case:?}: expected the run to report the records it moved, got {record:?}"
        );

        // The transfer really happened: the object the run wrote stands where the definition
        // sends it.
        let folder = if row.cataloging {
            format!("out/{}/schema_version=1", row.flow_name)
        } else {
            format!("out/{}", row.flow_name)
        };
        let written = send(
            &router,
            "s3",
            "GET",
            &format!("/{}/{folder}/{execution_id}", row.buckets.1),
            None,
            b"",
        )
        .await;
        assert!(
            written.is_ok(),
            "case {case:?}: expected the run's output object to stand at {folder:?}, got {}",
            written.status
        );

        // And so did the registration the definition asked for: the run reports it, and the
        // catalog holds the table it reports.
        let reported: Vec<String> = record
            .get("metadataCatalogDetails")
            .and_then(Value::as_array)
            .map(|details| {
                details
                    .iter()
                    .filter_map(|detail| Some(detail.get("tableName")?.as_str()?.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if !row.cataloging {
            assert!(
                reported.is_empty(),
                "case {case:?}: expected a flow naming no catalog to register nothing, got \
                 {reported:?}"
            );
            continue;
        }
        let flow_segment: String = row.flow_name.chars().filter(|one| *one != '-').collect();
        let schema_version_table = format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1");
        assert!(
            reported.contains(&schema_version_table),
            "case {case:?}: expected the run to report {schema_version_table:?}, got {reported:?}"
        );
        for detail in record
            .get("metadataCatalogDetails")
            .and_then(Value::as_array)
            .unwrap_or(&Vec::new())
        {
            assert_eq!(
                (
                    detail.get("catalogType").and_then(Value::as_str),
                    detail
                        .get("tableRegistrationOutput")
                        .and_then(|output| output.get("status"))
                        .and_then(Value::as_str)
                ),
                (Some("GLUE"), Some("Successful")),
                "case {case:?}: expected a successful GLUE registration, got {detail:?}"
            );
        }
        let held = catalog_tables(&router, case).await;
        for table in &reported {
            assert!(
                held.contains(table),
                "case {case:?}: expected the catalog to hold {table:?}, got {held:?}"
            );
        }
    }
}
