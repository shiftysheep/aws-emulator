// SPDX-License-Identifier: CC0-1.0

//! What a flow CATALOGS, driven over the wire: the Glue Data Catalog tables a run of a
//! cataloging flow registers, and the definition rule that makes such a run possible at all.
//!
//! The rules under test:
//!
//! * a definition whose `metadataCatalogConfig` names a Glue Data Catalog is storable only when
//!   every Amazon S3 destination carries `SCHEMA_VERSION` in its
//!   `s3OutputFormatConfig.prefixConfig.pathPrefixHierarchy`, before `EXECUTION_ID` — one that
//!   omits it, and one that stands the run above the version, is refused `ValidationException`
//!   with AppFlow's own sentence for that requirement and leaves no flow behind, by `CreateFlow`
//!   and by `UpdateFlow` alike;
//! * a RUN of such a flow registers what it wrote in the named database: the table of the schema
//!   version it transferred under, the table that stands for the newest version, and — only for a
//!   definition whose path separates the runs — the table of that one run. Each table stands at
//!   the location the run really wrote under and carries the columns the transferred records
//!   really have, and the run reports every registration as its own `metadataCatalogDetails`;
//! * re-defining the flow's field mapping advances its schema version, so the next run registers
//!   the NEXT version's table while the newest-version table keeps its name and follows the new
//!   version's location.
//!
//! Amazon AppFlow, Amazon S3 and Amazon Web Services Glue are mounted on ONE shared engine,
//! exactly as the router mounts them, so what is exercised is the hand-off between the three: the
//! AppFlow calls as the `restJson1` requests a client sends, the bucket writes as the path-style
//! Amazon S3 requests a client sends, and the catalog reads as the `awsJson1_1` requests a client
//! sends.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{appflow_bucket_policy, map_task, on_demand_trigger, ACCOUNT};

/// The Region every request here is signed for, and the host every one of them is addressed to.
const REGION: &str = "us-east-1";

/// How long a positive expectation keeps looking before giving up, and how long between looks.
///
/// Generous: what is waited on is the CONDITION — a run that has reached a terminal status and
/// reported its registrations — and never a span of the clock, so a loaded host takes more looks
/// rather than failing.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The database the fixture flows catalog into, and the prefix their tables are named with.
const DATABASE: &str = "appflow_catalog_db";
const TABLE_PREFIX: &str = "events";

/// The source records every run here transfers, and the fields they carry.
const SOURCE_CSV: &str = "order_id,amount\n1,7\n2,9\n";

/// One answer: the status, the error shape it named, and its body.
struct Answer {
    status: u16,
    error: String,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn string(&self, member: &str) -> String {
        self.json()
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Amazon AppFlow, Amazon S3 and the Glue Data Catalog on one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    /// Whether the Data Catalog is mounted beside them at all.
    catalog: bool,
}

impl Emulator {
    fn new() -> Self {
        Self::mounting(true)
    }

    /// The same emulator with NO Data Catalog mounted at all: the endpoint a registration is made
    /// over answers nothing for the catalog, which is the position a run is in when the catalog
    /// cannot be reached.
    fn without_a_catalog() -> Self {
        Self::mounting(false)
    }

    fn mounting(catalog: bool) -> Self {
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
        if catalog {
            router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
                engine,
            ));
        }
        Self { router, catalog }
    }

    async fn send(
        &self,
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
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::copy_from_slice(body))
                    .expect("the test request is well formed"),
            )
            .await;
        let (parts, body) = response.into_parts();
        let error = parts
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(|value| value.rsplit('/').next().unwrap_or(value).to_string())
            .or_else(|| {
                serde_json::from_slice::<Value>(&body)
                    .ok()?
                    .get("__type")?
                    .as_str()
                    .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
            })
            .unwrap_or_default();
        Answer {
            status: parts.status.as_u16(),
            error,
            body: body.to_vec(),
        }
    }

    /// One AppFlow operation, by the URI its `@http` trait binds it to.
    async fn appflow(&self, path: &str, body: &Value) -> Answer {
        self.send(
            "appflow",
            "POST",
            path,
            None,
            &serde_json::to_vec(body).expect("the request body serializes"),
        )
        .await
    }

    /// One Glue operation, as its `awsJson1_1` protocol addresses one.
    async fn glue(&self, operation: &str, body: &Value) -> Answer {
        self.send(
            "glue",
            "POST",
            "/",
            Some(&format!("AWSGlue.{operation}")),
            &serde_json::to_vec(body).expect("the request body serializes"),
        )
        .await
    }

    /// Stand up the buckets a run reads and writes, with the policy AppFlow asks a caller to
    /// place on them, the source object the run transfers, and the catalog database the flows
    /// register into.
    async fn stand_up(&self, buckets: &[&str]) {
        for bucket in buckets {
            let created = self.send("s3", "PUT", &format!("/{bucket}"), None, b"").await;
            assert!(
                created.is_ok(),
                "stand up {bucket}: expected CreateBucket to succeed, got {} {:?}",
                created.status,
                created.json()
            );
            let policy = appflow_bucket_policy(
                bucket,
                &["s3:ListBucket", "s3:GetObject", "s3:PutObject"],
            );
            let applied = self
                .send(
                    "s3",
                    "PUT",
                    &format!("/{bucket}?policy"),
                    None,
                    policy.to_string().as_bytes(),
                )
                .await;
            assert_eq!(
                applied.status, 204,
                "stand up {bucket}: expected PutBucketPolicy to succeed, got {}",
                applied.status
            );
        }
        let put = self
            .send(
                "s3",
                "PUT",
                &format!("/{}/in/orders.csv", buckets[0]),
                None,
                SOURCE_CSV.as_bytes(),
            )
            .await;
        assert!(
            put.is_ok(),
            "stand up the source object: expected PutObject to succeed, got {}",
            put.status
        );
        let database = self
            .glue(
                "CreateDatabase",
                &json!({ "DatabaseInput": { "Name": DATABASE } }),
            )
            .await;
        assert!(
            database.is_ok() || !self.catalog,
            "stand up the catalog database: expected CreateDatabase to succeed, got {} {:?}",
            database.status,
            database.json()
        );
    }

    /// The tables the catalog holds in the fixture database, keyed by name.
    async fn catalog_tables(&self) -> ::std::collections::BTreeMap<String, Value> {
        let answered = self
            .glue("GetTables", &json!({ "DatabaseName": DATABASE }))
            .await;
        assert!(
            answered.is_ok(),
            "expected GetTables to succeed, got {} {:?}",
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
                    .filter_map(|table| {
                        Some((table.get("Name")?.as_str()?.to_string(), table.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Start the flow `flow_name` and wait for the run it recorded to reach a terminal status,
    /// answering that run's own `ExecutionRecord`.
    ///
    /// Looks again until the CONDITION holds — the run has a terminal status — or [`DEADLINE`]
    /// passes, so nothing here depends on how fast this host runs.
    async fn run_to_completion(&self, case: &str, flow_name: &str) -> Value {
        let started = self
            .appflow("/start-flow", &json!({ "flowName": flow_name }))
            .await;
        assert!(
            started.is_ok(),
            "case {case:?}: expected StartFlow to succeed, got {} {:?}",
            started.status,
            started.json()
        );
        let execution_id = started.string("executionId");
        assert!(
            !execution_id.is_empty(),
            "case {case:?}: expected StartFlow to report the run it started, got {:?}",
            started.json()
        );
        let looking_since = ::std::time::Instant::now();
        loop {
            let records = self
                .appflow(
                    "/describe-flow-execution-records",
                    &json!({ "flowName": flow_name }),
                )
                .await;
            assert!(
                records.is_ok(),
                "case {case:?}: expected DescribeFlowExecutionRecords to succeed, got {} {:?}",
                records.status,
                records.json()
            );
            let record = records
                .json()
                .get("flowExecutions")
                .and_then(Value::as_array)
                .and_then(|runs| {
                    runs.iter()
                        .find(|run| {
                            run.get("executionId").and_then(Value::as_str) == Some(&execution_id)
                        })
                        .cloned()
                });
            if let Some(record) = record {
                let status = record
                    .get("executionStatus")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if status != "InProgress" {
                    return record;
                }
            }
            assert!(
                looking_since.elapsed() < DEADLINE,
                "case {case:?}: expected the run {execution_id} of {flow_name} to reach a \
                 terminal status, got {:?}",
                records.json()
            );
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// An Amazon S3 source naming the bucket and prefix the fixture object sits under.
fn source(bucket: &str) -> Value {
    json!({
        "connectorType": "S3",
        "sourceConnectorProperties": {
            "S3": {
                "bucketName": bucket,
                "bucketPrefix": "in",
                "s3InputFormatConfig": { "s3InputFileType": "CSV" }
            }
        }
    })
}

/// An Amazon S3 destination whose path hierarchy is `hierarchy`, or one that configures no
/// prefix at all for `None`.
fn destination(bucket: &str, hierarchy: Option<&[&str]>) -> Value {
    let mut properties = json!({ "bucketName": bucket, "bucketPrefix": "out" });
    if let Some(hierarchy) = hierarchy {
        properties["s3OutputFormatConfig"] = json!({
            "fileType": "CSV",
            "prefixConfig": { "pathPrefixHierarchy": hierarchy }
        });
    }
    json!({
        "connectorType": "S3",
        "destinationConnectorProperties": { "S3": properties }
    })
}

/// The Data Catalog configuration a cataloging definition carries.
fn cataloging() -> Value {
    json!({
        "glueDataCatalog": {
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/appflow-catalog"),
            "databaseName": DATABASE,
            "tablePrefix": TABLE_PREFIX
        }
    })
}

/// The definition of a cataloging flow writing under the path hierarchy `hierarchy`.
fn cataloging_flow(flow_name: &str, buckets: (&str, &str), hierarchy: Option<&[&str]>) -> Value {
    json!({
        "flowName": flow_name,
        "triggerConfig": on_demand_trigger(),
        "sourceFlowConfig": source(buckets.0),
        "destinationFlowConfigList": [destination(buckets.1, hierarchy)],
        "tasks": [map_task("order_id", "id"), map_task("amount", "amount")],
        "metadataCatalogConfig": cataloging()
    })
}

/// The `tableName` of every registration a run reported, in the order the run reported them.
fn registered_tables(record: &Value) -> Vec<String> {
    record
        .get("metadataCatalogDetails")
        .and_then(Value::as_array)
        .map(|details| {
            details
                .iter()
                .filter_map(|detail| Some(detail.get("tableName")?.as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the definition rule's table: the case, the path hierarchy the destination
/// declares, and the reason a store of such a definition is refused with.
type RefusalRow = (
    &'static str,
    Option<&'static [&'static str]>,
    Option<&'static str>,
);

/// RULE: a definition that names a Glue Data Catalog is storable only when every Amazon S3
/// destination carries SCHEMA_VERSION in its path hierarchy, before EXECUTION_ID — and the
/// refusal is AppFlow's own sentence for the requirement, with nothing stored.
///
/// The rows differ along the hierarchy the destination declares: none configured at all, an
/// empty one, each element alone, and both in each order. `CreateFlow` and `UpdateFlow` are held
/// to the same rule, each naming ITSELF in the refusal's envelope.
#[tokio::test]
async fn a_cataloging_definition_without_the_schema_version_in_its_path_is_refused() {
    let emulator = Emulator::new();
    emulator.stand_up(&["catalog-rule-in", "catalog-rule-out"]).await;
    // The flow a re-definition is applied to: stored with a path a registration can stand on, so
    // every refusal below is the re-definition's own.
    let stored = emulator
        .appflow(
            "/create-flow",
            &cataloging_flow(
                "catalog-rule-flow",
                ("catalog-rule-in", "catalog-rule-out"),
                Some(&["SCHEMA_VERSION"]),
            ),
        )
        .await;
    assert!(
        stored.is_ok(),
        "expected the base flow to be stored, got {} {:?}",
        stored.status,
        stored.json()
    );

    let rows: [RefusalRow; 6] = [
        (
            "no prefix configuration at all",
            None,
            Some(
                "SCHEMA_VERSION must be selected if Glue Data Catalog config is present: \
                 SCHEMA_VERSION must be present in the pathPrefixHierarchy",
            ),
        ),
        (
            "an empty hierarchy",
            Some(&[]),
            Some(
                "SCHEMA_VERSION must be selected if Glue Data Catalog config is present: \
                 SCHEMA_VERSION must be present in the pathPrefixHierarchy",
            ),
        ),
        (
            "the run alone",
            Some(&["EXECUTION_ID"]),
            Some(
                "SCHEMA_VERSION must be selected if Glue Data Catalog config is present: \
                 SCHEMA_VERSION must be present in the pathPrefixHierarchy",
            ),
        ),
        (
            "the run above the schema version",
            Some(&["EXECUTION_ID", "SCHEMA_VERSION"]),
            Some("SCHEMA_VERSION should come before EXECUTION_ID in the pathPrefixHierarchy"),
        ),
        ("the schema version alone", Some(&["SCHEMA_VERSION"]), None),
        (
            "the schema version above the run",
            Some(&["SCHEMA_VERSION", "EXECUTION_ID"]),
            None,
        ),
    ];
    for (case, hierarchy, expected) in rows {
        let flow_name = format!("catalog-rule-{}", case.replace(' ', "-"));
        let created = emulator
            .appflow(
                "/create-flow",
                &cataloging_flow(
                    &flow_name,
                    ("catalog-rule-in", "catalog-rule-out"),
                    hierarchy,
                ),
            )
            .await;
        let updated = emulator
            .appflow(
                "/update-flow",
                &cataloging_flow(
                    "catalog-rule-flow",
                    ("catalog-rule-in", "catalog-rule-out"),
                    hierarchy,
                ),
            )
            .await;
        match expected {
            None => {
                assert!(
                    created.is_ok() && updated.is_ok(),
                    "case {case:?}: expected both calls to succeed, got {} {:?} and {} {:?}",
                    created.status,
                    created.json(),
                    updated.status,
                    updated.json()
                );
                continue;
            }
            Some(reason) => {
                for (operation, request, answered) in [
                    ("Create Flow", "CreateFlow", &created),
                    ("Update Flow", "UpdateFlow", &updated),
                ] {
                    let expected_message = format!("{operation} request failed: [{reason}]");
                    assert_eq!(
                        (
                            answered.status,
                            answered.error.as_str(),
                            answered.string("message")
                        ),
                        (400, "ValidationException", expected_message.clone()),
                        "case {case:?} ({request}): expected 400 ValidationException \
                         {expected_message:?}, got {} {:?} {:?}",
                        answered.status,
                        answered.error,
                        answered.json()
                    );
                }
                // Nothing is stored for a refused create: the flow that was never accepted is a
                // flow the account does not have.
                let described = emulator
                    .appflow("/describe-flow", &json!({ "flowName": flow_name }))
                    .await;
                assert_eq!(
                    (described.status, described.error.as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: expected the refused flow to be absent, got {} {:?}",
                    described.status,
                    described.json()
                );
            }
        }
    }
}

/// RULE: a run of a cataloging flow registers what it wrote in the named database — the table of
/// the schema version it transferred under, the table standing for the newest version, and the
/// table of that one run only where the destination path separates the runs — and reports every
/// registration on the run itself.
///
/// The rows differ along whether the destination path separates the runs, which is what decides
/// how many tables one run registers at all.
#[tokio::test]
async fn a_cataloging_run_registers_the_tables_its_output_stands_at() {
    for (case, hierarchy, per_run_table) in [
        (
            "a path carrying the schema version alone",
            vec!["SCHEMA_VERSION"],
            false,
        ),
        (
            "a path carrying the schema version above the run",
            vec!["SCHEMA_VERSION", "EXECUTION_ID"],
            true,
        ),
    ] {
        let emulator = Emulator::new();
        emulator.stand_up(&["cataloged-in", "cataloged-out"]).await;
        let flow_name = "cataloged-orders-flow";
        let created = emulator
            .appflow(
                "/create-flow",
                &cataloging_flow(
                    flow_name,
                    ("cataloged-in", "cataloged-out"),
                    Some(&hierarchy),
                ),
            )
            .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.json()
        );

        let record = emulator.run_to_completion(case, flow_name).await;
        assert_eq!(
            record.get("executionStatus").and_then(Value::as_str),
            Some("Successful"),
            "case {case:?}: expected the run to succeed, got {record:?}"
        );
        let execution_id = record
            .get("executionId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let flow_segment = flow_name.replace('-', "_");
        let run_segment: String = execution_id.chars().filter(|c| *c != '-').collect();
        let schema_version_table = format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1");
        let per_run = format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1_{run_segment}");

        // Every registration the run reported was made, and each one is reported as successful.
        let reported = registered_tables(&record);
        assert!(
            reported.contains(&schema_version_table),
            "case {case:?}: expected the run to report {schema_version_table:?}, got {reported:?}"
        );
        assert_eq!(
            reported.contains(&per_run),
            per_run_table,
            "case {case:?}: expected a per-run registration {per_run_table}, got {reported:?}"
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

        // And the catalog really holds them: at the location the run wrote under, with the
        // columns the transferred records carry.
        let tables = emulator.catalog_tables().await;
        for table in &reported {
            let held = tables.get(table);
            assert!(
                held.is_some(),
                "case {case:?}: expected the catalog to hold {table:?}, got {:?}",
                tables.keys().collect::<Vec<&String>>()
            );
            let storage = held
                .and_then(|table| table.get("StorageDescriptor"))
                .cloned()
                .unwrap_or(Value::Null);
            let columns: Vec<String> = storage
                .get("Columns")
                .and_then(Value::as_array)
                .map(|columns| {
                    columns
                        .iter()
                        .filter_map(|column| Some(column.get("Name")?.as_str()?.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                columns,
                vec!["id".to_string(), "amount".to_string()],
                "case {case:?}: expected {table:?} to carry the mapped columns, got {columns:?}"
            );
            let location = storage
                .get("Location")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let expected_location =
                format!("s3://cataloged-out/out/{flow_name}/schema_version=1/");
            let expected_run_location = format!(
                "s3://cataloged-out/out/{flow_name}/schema_version=1/{execution_id}/"
            );
            let expected = if *table == per_run {
                &expected_run_location
            } else {
                &expected_location
            };
            assert_eq!(
                &location, expected,
                "case {case:?}: expected {table:?} to stand at {expected:?}, got {location:?}"
            );
        }

        // The object the run wrote really stands under that location, so the tables describe data
        // and not a path nothing wrote at.
        let written = emulator
            .send(
                "s3",
                "GET",
                &format!("/cataloged-out/out/{flow_name}/schema_version=1/{execution_id}"),
                None,
                b"",
            )
            .await;
        assert!(
            written.is_ok(),
            "case {case:?}: expected the run's output to stand at the cataloged location, got {}",
            written.status
        );
    }
}

/// RULE: re-defining a cataloging flow's field mapping advances its schema version, so the next
/// run registers the NEXT version's table, while the table standing for the newest version keeps
/// its name and follows that version's location.
#[tokio::test]
async fn a_mapping_change_registers_the_next_schema_versions_table() {
    let emulator = Emulator::new();
    emulator.stand_up(&["evolving-in", "evolving-out"]).await;
    let flow_name = "evolving-orders-flow";
    let created = emulator
        .appflow(
            "/create-flow",
            &cataloging_flow(
                flow_name,
                ("evolving-in", "evolving-out"),
                Some(&["SCHEMA_VERSION"]),
            ),
        )
        .await;
    assert!(
        created.is_ok(),
        "expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.json()
    );
    let first = emulator.run_to_completion("the first version", flow_name).await;
    let flow_segment = flow_name.replace('-', "_");
    assert!(
        registered_tables(&first).contains(&format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1")),
        "expected the first run to register the first version's table, got {:?}",
        registered_tables(&first)
    );
    let latest: Vec<String> = registered_tables(&first)
        .into_iter()
        .filter(|table| table.ends_with("_latest"))
        .collect();
    assert_eq!(
        latest.len(),
        1,
        "expected exactly one newest-version table, got {latest:?}"
    );

    // The mapping changes, which is one of the settings a schema version counts.
    let updated = emulator
        .appflow(
            "/update-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": source("evolving-in"),
                "destinationFlowConfigList": [
                    destination("evolving-out", Some(&["SCHEMA_VERSION"]))
                ],
                "tasks": [map_task("order_id", "order"), map_task("amount", "amount")],
                "metadataCatalogConfig": cataloging()
            }),
        )
        .await;
    assert!(
        updated.is_ok(),
        "expected UpdateFlow to succeed, got {} {:?}",
        updated.status,
        updated.json()
    );
    let second = emulator
        .run_to_completion("the second version", flow_name)
        .await;
    let registered = registered_tables(&second);
    assert!(
        registered.contains(&format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv2")),
        "expected the second run to register the next version's table, got {registered:?}"
    );
    assert!(
        registered.contains(&latest[0]),
        "expected the newest-version table to keep its name, got {registered:?}"
    );

    // The newest-version table now stands at the SECOND version's location, and the first
    // version's table still stands at the first's.
    let tables = emulator.catalog_tables().await;
    for (table, expected_version) in [
        (format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1"), 1),
        (format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv2"), 2),
        (latest[0].clone(), 2),
    ] {
        let location = tables
            .get(&table)
            .and_then(|held| held.get("StorageDescriptor"))
            .and_then(|storage| storage.get("Location"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let expected =
            format!("s3://evolving-out/out/{flow_name}/schema_version={expected_version}/");
        assert_eq!(
            location, expected,
            "case {table:?}: expected the table to stand at {expected:?}, got {location:?}"
        );
    }
}

/// One row of the registration-outcome table: the case, whether the Data Catalog is mounted at
/// all, the path hierarchy the destination declares, and the buckets and flow the row drives.
struct OutcomeRow {
    case: &'static str,
    /// Whether the catalog this flow names can be reached at all.
    reachable_catalog: bool,
    hierarchy: &'static [&'static str],
    buckets: (&'static str, &'static str),
    flow_name: &'static str,
}

/// RULE: a run of a cataloging flow always reaches a terminal `executionStatus` and reports one
/// `metadataCatalogDetail` per table it registered — named `<tablePrefix>_appflow_<flow name
/// normalised to a Hive-compatible identifier>` followed by the schema version it ran under, by
/// the flow's creation epoch and `latest`, and (where the path separates the runs) by that version
/// and the run's own identifier without its hyphens — whose `tableRegistrationOutput` reports
/// `Successful` with one resource when the catalog took the table and `Error` with the reason when
/// the catalog could not be reached at all.
///
/// The rows differ along whether the catalog answers and along whether the destination path
/// separates the runs, which is what decides how many tables a run registers; the flow is named
/// with hyphens in every row, since the normalisation is part of what is asserted.
#[tokio::test]
async fn a_cataloging_run_settles_and_reports_every_registration_it_attempted() {
    let rows = [
        OutcomeRow {
            case: "a reachable catalog, the schema version alone",
            reachable_catalog: true,
            hierarchy: &["SCHEMA_VERSION"],
            buckets: ("outcome-held-in", "outcome-held-out"),
            flow_name: "outcome-held-flow",
        },
        OutcomeRow {
            case: "a reachable catalog, the path separating the runs",
            reachable_catalog: true,
            hierarchy: &["SCHEMA_VERSION", "EXECUTION_ID"],
            buckets: ("outcome-runs-in", "outcome-runs-out"),
            flow_name: "outcome-runs-flow",
        },
        OutcomeRow {
            case: "a catalog that cannot be reached, the schema version alone",
            reachable_catalog: false,
            hierarchy: &["SCHEMA_VERSION"],
            buckets: ("outcome-absent-in", "outcome-absent-out"),
            flow_name: "outcome-absent-flow",
        },
        OutcomeRow {
            case: "a catalog that cannot be reached, the path separating the runs",
            reachable_catalog: false,
            hierarchy: &["SCHEMA_VERSION", "EXECUTION_ID"],
            buckets: ("outcome-absent-runs-in", "outcome-absent-runs-out"),
            flow_name: "outcome-absent-runs-flow",
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = if row.reachable_catalog {
            Emulator::new()
        } else {
            Emulator::without_a_catalog()
        };
        emulator
            .stand_up(&[row.buckets.0, row.buckets.1])
            .await;
        let created = emulator
            .appflow(
                "/create-flow",
                &cataloging_flow(row.flow_name, row.buckets, Some(row.hierarchy)),
            )
            .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.json()
        );
        // The instant the newest-version table is named after, as the flow itself reports it.
        let described = emulator
            .appflow("/describe-flow", &json!({ "flowName": row.flow_name }))
            .await;
        assert!(
            described.is_ok(),
            "case {case:?}: expected DescribeFlow to succeed, got {} {:?}",
            described.status,
            described.json()
        );
        let created_epoch = described
            .json()
            .get("createdAt")
            .and_then(Value::as_f64)
            .unwrap_or_default() as u64;

        // The run REACHES a terminal status whether or not its catalog can be reached, and it is
        // the transfer it performed either way.
        let record = emulator.run_to_completion(case, row.flow_name).await;
        assert_eq!(
            record.get("executionStatus").and_then(Value::as_str),
            Some("Successful"),
            "case {case:?}: expected the transfer to succeed, got {record:?}"
        );
        assert_eq!(
            record
                .get("executionResult")
                .and_then(|result| result.get("recordsProcessed"))
                .and_then(Value::as_i64),
            Some(2),
            "case {case:?}: expected the run to report the records it moved, got {record:?}"
        );

        // And it reports EVERY registration it attempted, under the names the rule gives them.
        let execution_id = record
            .get("executionId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let flow_segment = row.flow_name.replace('-', "_");
        let run_segment: String = execution_id.chars().filter(|one| *one != '-').collect();
        let mut expected = vec![
            format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1"),
            format!("{TABLE_PREFIX}_appflow_{flow_segment}_{created_epoch}_latest"),
        ];
        if row.hierarchy.contains(&"EXECUTION_ID") {
            expected.push(format!(
                "{TABLE_PREFIX}_appflow_{flow_segment}_sv1_{run_segment}"
            ));
        }
        let reported = registered_tables(&record);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the run to report {expected:?}, got {reported:?}"
        );
        for detail in record
            .get("metadataCatalogDetails")
            .and_then(Value::as_array)
            .unwrap_or(&Vec::new())
        {
            let output = detail
                .get("tableRegistrationOutput")
                .cloned()
                .unwrap_or(Value::Null);
            let status = output.get("status").and_then(Value::as_str);
            let result = output.get("result").and_then(Value::as_str);
            let message = output.get("message").and_then(Value::as_str);
            assert_eq!(
                detail.get("catalogType").and_then(Value::as_str),
                Some("GLUE"),
                "case {case:?}: expected a GLUE registration, got {detail:?}"
            );
            if row.reachable_catalog {
                assert_eq!(
                    (status, result, message),
                    (Some("Successful"), Some("1"), None),
                    "case {case:?}: expected the catalog to have taken the table, got {detail:?}"
                );
            } else {
                assert_eq!(
                    (status, result),
                    (Some("Error"), None),
                    "case {case:?}: expected a failed registration, got {detail:?}"
                );
                assert!(
                    message.is_some_and(|message| !message.is_empty()),
                    "case {case:?}: expected the registration to say why it failed, got {detail:?}"
                );
            }
        }

        // A reachable catalog really holds every table the run reported, under those names.
        if row.reachable_catalog {
            let held = emulator.catalog_tables().await;
            for table in &reported {
                assert!(
                    held.contains_key(table),
                    "case {case:?}: expected the catalog to hold {table:?}, got {:?}",
                    held.keys().collect::<Vec<&String>>()
                );
            }
        }
    }
}
