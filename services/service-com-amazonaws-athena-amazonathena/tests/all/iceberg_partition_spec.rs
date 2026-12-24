// SPDX-License-Identifier: CC0-1.0

//! A `CREATE TABLE` of the ICEBERG open table format whose `PARTITIONED BY` clause declares
//! TRANSFORMS of the table's own columns, driven end to end over the same router the emulator
//! boots.
//!
//! THE RULE UNDER TEST: a table of that format is partitioned by a TRANSFORM of one of its
//! columns rather than by a partition column of its own — the column stays a column its records
//! carry — so `PARTITIONED BY (<transform>(<column>))` is a statement the service ACCEPTS
//! (`StartQueryExecution` answers a `QueryExecutionId`, the model's `InvalidRequestException`
//! being for a request it cannot accept at all), and what the table is partitioned by is recorded
//! in its own metadata as the PARTITION SPEC: one field per entry of the clause, each naming the
//! field Iceberg names it (`<column>_<transform>`), the transform the spec states and the field
//! id of the column it reads, numbered from the id Iceberg assigns partition fields from. The
//! catalog entry records no partition key at all, the table's schema still declares every column,
//! and the table is readable the instant it is created.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: which transform
//! the clause writes, how many fields it declares, whether a width is written beside the column,
//! an identity field among the transforms, and the format version the create asks for.
//!
//! Nothing here reads the metadata by hand from the inside: the pointer comes back through Glue's
//! own `GetTable` and the document through Amazon S3's `GetObject`, so what is asserted is what a
//! client of each service sees.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket every table here keeps its objects in.
const BUCKET: &str = "athena-iceberg-partitioned";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-iceberg-partitioned/results/";

/// The database every table here lives in.
const DATABASE: &str = "iceberg_partitioned";

/// The table parameter that points at an Iceberg table's metadata document.
const METADATA_LOCATION_PARAMETER: &str = "metadata_location";

/// The partition field id Iceberg assigns a spec's fields from: "partition field IDs must be
/// assigned from 1000".
const FIRST_PARTITION_FIELD_ID: i64 = 1000;

/// How long a poll waits for a started query to settle. Generous: what is asserted is that the
/// execution reaches a terminal state, never how fast the host got there.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header naming `service` in its credential scope — the routing key the
/// router claims a request by. Nothing is verified: this harness turns request authentication
/// off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// Athena, Glue and Amazon S3 mounted on ONE shared engine, the way the router mounts every
/// service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One call to `service`, and its HTTP status and parsed body: Athena over its own `restJson1`
/// routes, and every other service over the awsJson1_1 front door it speaks.
async fn call(
    router: &MultiServiceRouter,
    service: &str,
    target: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = if service == "athena" {
        crate::harness::athena_request(crate::harness::ACCOUNT_ACCESS_KEY_ID, operation, body)
    } else {
        crate::harness::aws_json_request(service, target, operation, body)
    };
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Glue call that must succeed.
async fn glue_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answer) = call(router, "glue", "AWSGlue", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Glue {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// The bytes the object store holds at `key` of [`BUCKET`].
async fn object_body(router: &MultiServiceRouter, case: &str, key: &str) -> Vec<u8> {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/{BUCKET}/{key}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: s3://{BUCKET}/{key} must be there, got {}",
        response.status()
    );
    response.body().to_vec()
}

/// Create the bucket and the database this suite starts from.
async fn given_bucket_and_database(router: &MultiServiceRouter, case: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{BUCKET}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: creating s3://{BUCKET} must succeed, got {}",
        response.status()
    );
    glue_ok(
        router,
        case,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
}

/// Submit `sql`, require the submission to be ACCEPTED, and answer its `QueryExecutionId`.
async fn accepted(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
    let (status, answer) = call(
        router,
        "athena",
        "AmazonAthena",
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": DATABASE, "Catalog": "awsdatacatalog" },
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the submission of {sql} must be accepted, got {status} with {answer}"
    );
    answer["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
        .to_string()
}

/// Poll `id` until its execution is terminal, and answer the whole `QueryExecution` view.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            "athena",
            "AmazonAthena",
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetQueryExecution must answer 200, got {status} with {body}"
        );
        let state = body["QueryExecution"]["Status"]["State"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == QUERY_STATE_SUCCEEDED || state == QUERY_STATE_FAILED {
            return body["QueryExecution"].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never reached a terminal state, last saw {body}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` to completion and require it to settle SUCCEEDED, answering the execution id.
async fn ran(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
    let id = accepted(router, case, sql).await;
    let execution = settled(router, case, &id).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {}",
        execution["Status"]
    );
    id
}

/// One row of the table: the definition the statement writes, and the partition spec the table's
/// metadata must then state.
struct Partitioned {
    /// What this row is about.
    case: &'static str,
    /// The table the statement defines.
    table: &'static str,
    /// Its column list, as written.
    columns: &'static str,
    /// The entries of its `PARTITIONED BY` clause, as written.
    clause: &'static str,
    /// The `TBLPROPERTIES` the statement declares, as written.
    properties: &'static str,
    /// The columns the table's schema must still declare, in order.
    schema: &'static [&'static str],
    /// The fields the partition spec must state, each as its name, the transform the spec
    /// states, and the schema field id of the column it reads.
    fields: &'static [(&'static str, &'static str, i64)],
}

/// The definitions: one row per shape of partition clause.
fn cases() -> Vec<Partitioned> {
    vec![
        Partitioned {
            case: "a day transform, the recorded form",
            table: "readings",
            columns: "(id string, ts timestamp)",
            clause: "day(ts)",
            properties: "('table_type'='ICEBERG')",
            schema: &["id", "ts"],
            fields: &[("ts_day", "day", 2)],
        },
        Partitioned {
            case: "a month transform over the same column",
            table: "monthly",
            columns: "(id string, ts timestamp)",
            clause: "month(ts)",
            properties: "('table_type'='ICEBERG')",
            schema: &["id", "ts"],
            fields: &[("ts_month", "month", 2)],
        },
        Partitioned {
            case: "an identity field beside a bucketing transform",
            table: "bucketed",
            columns: "(id string, ts timestamp)",
            clause: "id, bucket(16, ts)",
            properties: "('table_type'='ICEBERG')",
            schema: &["id", "ts"],
            fields: &[("id", "identity", 1), ("ts_bucket", "bucket[16]", 2)],
        },
        Partitioned {
            case: "a truncating transform, whose width is written after its column",
            table: "truncated",
            columns: "(name string, amount double)",
            clause: "truncate(name, 4)",
            properties: "('table_type'='ICEBERG')",
            schema: &["name", "amount"],
            fields: &[("name_trunc", "truncate[4]", 1)],
        },
        Partitioned {
            case: "an hour transform on a table of format version 1",
            table: "hourly",
            columns: "(id string, ts timestamp)",
            clause: "HOUR(ts)",
            properties: "('table_type'='ICEBERG', 'format-version'='1')",
            schema: &["id", "ts"],
            fields: &[("ts_hour", "hour", 2)],
        },
    ]
}

/// A create whose partition clause declares transforms is accepted, and the table it defines
/// records those transforms as its partition spec.
#[::tokio::test]
async fn a_partition_transform_is_accepted_and_recorded_as_the_table_s_partition_spec() {
    let router = emulator();
    given_bucket_and_database(&router, "iceberg partition transforms").await;

    for case in cases() {
        let location = format!("s3://{BUCKET}/{}/", case.table);
        ran(
            &router,
            case.case,
            &format!(
                "CREATE TABLE {} {} PARTITIONED BY ({}) LOCATION '{location}' TBLPROPERTIES {}",
                case.table, case.columns, case.clause, case.properties
            ),
        )
        .await;

        // The catalog entry records NO partition key: the columns the transforms read are
        // columns of the table, and what it is partitioned by lives in its metadata.
        let stored = glue_ok(
            &router,
            case.case,
            "GetTable",
            &json!({ "DatabaseName": DATABASE, "Name": case.table }),
        )
        .await["Table"]
            .clone();
        let keys = stored["PartitionKeys"].as_array().cloned().unwrap_or_default();
        assert!(
            keys.is_empty(),
            "case {:?}: a hidden partition is no partition key of the entry, got {keys:?}",
            case.case
        );
        let declared: Vec<String> = stored["StorageDescriptor"]["Columns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|column| column["Name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            declared, case.schema,
            "case {:?}: expected the columns {:?}, got {declared:?}",
            case.case, case.schema
        );

        // The metadata document the entry points at states the spec the clause declared.
        let pointer = stored["Parameters"][METADATA_LOCATION_PARAMETER]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the entry must name its metadata location, got {stored}",
                    case.case
                )
            })
            .to_string();
        let key = pointer
            .strip_prefix(&format!("s3://{BUCKET}/"))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {pointer} must name an object of s3://{BUCKET}",
                    case.case
                )
            })
            .to_string();
        let body = object_body(&router, case.case, &key).await;
        let document: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the metadata object must be a JSON document, got {error}",
                case.case
            )
        });
        let specs = document["partition-specs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            specs.len(),
            1,
            "case {:?}: a created table states one partition spec, got {document}",
            case.case
        );
        let stated: Vec<(String, String, i64, i64)> = specs
            .first()
            .and_then(|spec| spec["fields"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|field| {
                (
                    field["name"].as_str().unwrap_or_default().to_string(),
                    field["transform"].as_str().unwrap_or_default().to_string(),
                    field["source-id"].as_i64().unwrap_or_default(),
                    field["field-id"].as_i64().unwrap_or_default(),
                )
            })
            .collect();
        let expected: Vec<(String, String, i64, i64)> = case
            .fields
            .iter()
            .enumerate()
            .map(|(position, (name, transform, source))| {
                (
                    (*name).to_string(),
                    (*transform).to_string(),
                    *source,
                    FIRST_PARTITION_FIELD_ID + i64::try_from(position).unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            stated, expected,
            "case {:?}: expected the partition fields {expected:?}, got {stated:?}",
            case.case
        );
        assert_eq!(
            document["default-spec-id"].as_i64(),
            specs.first().and_then(|spec| spec["spec-id"].as_i64()),
            "case {:?}: the table's default spec is the one it states, got {document}",
            case.case
        );
        assert_eq!(
            document["last-partition-id"].as_i64(),
            expected.last().map(|(_, _, _, field_id)| *field_id),
            "case {:?}: the last assigned partition field id is the last field's, got \
             {document}",
            case.case
        );
        // Version 1 of the format states the current spec in a singular field beside the list,
        // so a document carrying one states the same fields there.
        if let Some(singular) = document.get("partition-spec") {
            assert_eq!(
                singular,
                &specs.first().map(|spec| spec["fields"].clone()).unwrap_or(Value::Null),
                "case {:?}: the singular spec must state the same fields, got {document}",
                case.case
            );
        }

        // And the table is readable at once, holding no row: the statement really ran.
        let id = ran(
            &router,
            case.case,
            &format!("SELECT * FROM \"{DATABASE}\".\"{}\"", case.table),
        )
        .await;
        let (status, results) = call(
            &router,
            "athena",
            "AmazonAthena",
            "GetQueryResults",
            &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: GetQueryResults must answer 200, got {status} with {results}",
            case.case
        );
        let rows = results["ResultSet"]["Rows"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            rows.len() <= 1,
            "case {:?}: a table nothing has committed to holds no data row, got {rows:?}",
            case.case
        );
    }
}
