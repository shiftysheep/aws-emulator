// SPDX-License-Identifier: CC0-1.0

//! The two statements Athena serves WITHOUT reading the data under a table's location: the one
//! that asks for a PLAN, and the one that defines a table from a query's schema alone.
//!
//! The rules under test:
//!
//! * `EXPLAIN <statement>` only PLANS the statement it names, so the execution scans no data
//!   at all (`Statistics.DataScannedInBytes` is 0) and its result set carries the plan the
//!   engine computed, whose lines name the relations the statement would read — while the
//!   forms that do run it (the statement itself, and `EXPLAIN ANALYZE`) scan the data they
//!   read;
//! * `CREATE TABLE … AS <query> WITH NO DATA` registers the table the query's schema
//!   describes, with no rows and no objects under its location, and scans nothing — and the
//!   same statement aimed at a location that already holds objects is refused as a query,
//!   leaving no table behind.
//!
//! Every database, table and object is created over the real wire of the service that owns it,
//! and every call goes through the same `MultiServiceRouter` the emulator boots.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket the tables below keep their data in.
const BUCKET: &str = "athena-explain-plans";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-explain-plans/results/";

/// The database every table below is registered in.
const DATABASE: &str = "explain_db";

/// The table the plan suite reads, and the single object under its location.
const TABLE: &str = "readings";

/// The data object under that table's location: one record per line, fields separated by a
/// comma.
const DATA: &str = "ok,1\nno,2\nyes,3\n";

/// How long a poll waits for a started query to settle. Generous: what is asserted is the
/// state the execution reaches, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The one column a statement that asks for a plan answers with.
const QUERY_PLAN_COLUMN: &str = "Query Plan";

/// A SigV4 `Authorization` header naming `service` in its credential scope — the routing key
/// the router claims a request by. Nothing is verified: this harness turns request
/// authentication off.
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

/// One call to `service`, and the status and body it answered.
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

/// One Athena call that must answer 200.
async fn athena_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, "athena", "AmazonAthena", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One Glue call that must answer 200.
async fn glue_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, "glue", "AWSGlue", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Glue {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Write one object at `path`, which for a bare bucket name creates the bucket.
async fn s3_put(router: &MultiServiceRouter, case: &str, path: &str, body: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: writing s3://{path} must succeed, got {}",
        response.status()
    );
}

/// The keys under `prefix` of the suite's bucket, as Amazon S3 lists them.
async fn s3_keys(router: &MultiServiceRouter, case: &str, prefix: &str) -> Vec<String> {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/{BUCKET}?list-type=2&prefix={prefix}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: listing s3://{BUCKET}/{prefix} must succeed, got {}",
        response.status()
    );
    let body = String::from_utf8_lossy(response.body()).to_string();
    body.split("<Key>")
        .skip(1)
        .filter_map(|tail| tail.split_once("</Key>"))
        .map(|(key, _)| key.to_string())
        .collect()
}

/// Start one query and answer the `QueryExecutionId` it minted.
async fn start(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
    let answer = athena_ok(
        router,
        case,
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": DATABASE },
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    answer["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
        .to_string()
}

/// The `QueryExecution` of `id` once it is TERMINAL, polled until it is or
/// [`SETTLE_DEADLINE`] passes — the completion is owed a span after the submit, so what is
/// waited for is the condition and never a fixed time.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let started = Instant::now();
    loop {
        let body = athena_ok(
            router,
            case,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        let execution = body["QueryExecution"].clone();
        let state = execution["Status"]["State"].as_str().unwrap_or_default();
        if state == QUERY_STATE_SUCCEEDED || state == QUERY_STATE_FAILED {
            return execution;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the execution never reached a terminal state, last saw {execution}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` to a terminal state and answer the execution it settled as.
async fn run(router: &MultiServiceRouter, case: &str, sql: &str) -> (String, Value) {
    let id = start(router, case, sql).await;
    let execution = settled(router, case, &id).await;
    (id, execution)
}

/// Run `sql`, require it SUCCEEDED, and answer its id and execution.
async fn run_ok(router: &MultiServiceRouter, case: &str, sql: &str) -> (String, Value) {
    let (id, execution) = run(router, case, sql).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {execution}"
    );
    (id, execution)
}

/// What one execution reports it SCANNED.
fn scanned(case: &str, execution: &Value) -> i64 {
    execution["Statistics"]["DataScannedInBytes"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a scanned-bytes measure, got {execution}"))
}

/// The result set of the execution `id`: the `ColumnInfo` names, and the text of each row.
async fn results(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
) -> (Vec<String>, Vec<Vec<Option<String>>>) {
    let body = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 200 }),
    )
    .await;
    let columns = body["ResultSet"]["ResultSetMetadata"]["ColumnInfo"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|column| column["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    let rows = body["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| {
            row["Data"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .collect();
    (columns, rows)
}

/// The plan one execution answered, as the lines of its one column joined.
async fn plan_text(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let (columns, rows) = results(router, case, id).await;
    assert_eq!(
        columns,
        vec![QUERY_PLAN_COLUMN.to_string()],
        "case {case:?}: expected the one {QUERY_PLAN_COLUMN:?} column, got {columns:?}"
    );
    rows.iter()
        .filter_map(|row| row.first().cloned().flatten())
        .collect::<Vec<String>>()
        .join("\n")
}

/// The database, the bucket, the data object and the table every suite reads.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    s3_put(&router, "setup", &format!("/{BUCKET}"), "").await;
    s3_put(
        &router,
        "setup",
        &format!("/{BUCKET}/data/{TABLE}/rows.csv"),
        DATA,
    )
    .await;
    glue_ok(
        &router,
        "setup",
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    glue_ok(
        &router,
        "setup",
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": TABLE,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Location": format!("s3://{BUCKET}/data/{TABLE}/"),
                    "Columns": [
                        { "Name": "code", "Type": "string" },
                        { "Name": "n", "Type": "int" },
                    ],
                    "SerdeInfo": {
                        "SerializationLibrary":
                            "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe",
                        "Parameters": { "field.delim": "," },
                    },
                },
            },
        }),
    )
    .await;
    router
}

/// RULE: a statement that asks for the PLAN of another one plans it without reading any of
/// the data it would read — the execution scans 0 bytes — and answers the plan the engine
/// computed, whose lines name the relations the planned statement reads; the form that RUNS
/// the statement as well scans the data that run read and reports what it produced, and the
/// statement itself scans it and answers its rows.
///
/// The rows differ along the form submitted over one and the same table: the read itself, the
/// plan of it, the plan of an aggregate and of a filtered read over it, and the plan that also
/// runs it.
#[tokio::test]
async fn a_plan_is_computed_without_scanning_the_data_the_statement_reads() {
    let router = seeded().await;
    let table = format!("{DATABASE}.{TABLE}");
    let scanned_data = i64::try_from(DATA.len()).expect("the object's size fits");
    let records = DATA.lines().count();

    // (case, the statement submitted, what it must scan, the texts its plan must carry — none
    // for a statement that answers no plan at all)
    let rows: Vec<(&str, String, i64, Vec<String>)> = vec![
        (
            "the read itself",
            format!("SELECT code FROM {table}"),
            scanned_data,
            Vec::new(),
        ),
        (
            "the plan of that read",
            format!("EXPLAIN SELECT code FROM {table}"),
            0,
            vec![TABLE.to_string()],
        ),
        (
            "the plan of an aggregate over it",
            format!("EXPLAIN SELECT count(*) AS n FROM {table}"),
            0,
            vec![TABLE.to_string()],
        ),
        (
            "the plan of a filtered read of it",
            format!("EXPLAIN SELECT code FROM {table} WHERE n > 1"),
            0,
            vec![TABLE.to_string()],
        ),
        (
            "the same plan written in lower case",
            format!("explain select code from {table}"),
            0,
            vec![TABLE.to_string()],
        ),
        (
            // The plan of a RUN: it reads the data the statement reads, and reports the rows
            // that run really produced — one per record of the object behind the table.
            "the plan that also runs the statement",
            format!("EXPLAIN ANALYZE SELECT code FROM {table}"),
            scanned_data,
            vec![TABLE.to_string(), format!("{records} rows")],
        ),
    ];

    for (case, sql, expected, named) in &rows {
        let (id, execution) = run_ok(&router, case, sql).await;
        if !named.is_empty() {
            let plan = plan_text(&router, case, &id).await;
            for named in named {
                assert!(
                    plan.contains(named.as_str()),
                    "case {case:?}: expected the plan to carry {named:?}, got {plan:?}"
                );
            }
        }
        let actual = scanned(case, &execution);
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected {expected} bytes scanned, got {actual}"
        );
    }
}

/// RULE: `CREATE TABLE … AS <query> WITH NO DATA` registers the table the query's schema
/// describes and writes no rows at all: the catalog holds the table at its location, a read of
/// it answers no rows, nothing was written under that location, and the statement scanned
/// nothing — and the same statement aimed at a location that already holds objects is refused
/// as a query, leaving no table behind.
///
/// The rows differ along the query the table is defined from (a projection of constants, a
/// read of a catalog table, a filtered read) and along whether the location is free.
#[tokio::test]
async fn a_table_defined_with_no_data_is_registered_empty_at_its_location() {
    let router = seeded().await;
    let table = format!("{DATABASE}.{TABLE}");

    // (case, the table defined, the query it is defined from, the columns it must declare)
    let rows: Vec<(&str, &str, String, Vec<&str>)> = vec![
        (
            "a projection of constants",
            "empty_constants",
            "SELECT 1 AS id".to_string(),
            vec!["id"],
        ),
        (
            "a read of a catalog table",
            "empty_copy",
            format!("SELECT code, n FROM {table}"),
            vec!["code", "n"],
        ),
        (
            "a filtered read of a catalog table",
            "empty_filtered",
            format!("SELECT code FROM {table} WHERE n > 1"),
            vec!["code"],
        ),
    ];

    for (case, defined, query, columns) in &rows {
        let location = format!("s3://{BUCKET}/{defined}/");
        let (_, execution) = run_ok(
            &router,
            case,
            &format!(
                "CREATE TABLE {DATABASE}.{defined} WITH (format = 'TEXTFILE', \
                 external_location = '{location}') AS {query} WITH NO DATA"
            ),
        )
        .await;
        let actual = scanned(case, &execution);
        assert_eq!(
            actual, 0,
            "case {case:?}: a schema-only definition scans nothing, got {actual}"
        );

        // The catalog holds the table, at the location the statement named, with the columns
        // the query projects.
        let held = glue_ok(
            &router,
            case,
            "GetTable",
            &json!({ "DatabaseName": DATABASE, "Name": defined }),
        )
        .await;
        let declared: Vec<String> = held["Table"]["StorageDescriptor"]["Columns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|column| column["Name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            declared,
            columns.iter().map(|name| (*name).to_string()).collect::<Vec<String>>(),
            "case {case:?}: expected the query's columns, got {held}"
        );
        assert_eq!(
            held["Table"]["StorageDescriptor"]["Location"]
                .as_str()
                .map(|held| held.trim_end_matches('/')),
            Some(location.trim_end_matches('/')),
            "case {case:?}: expected the table at {location:?}, got {held}"
        );

        // Nothing was written under that location, and a read of the table answers no rows.
        let keys = s3_keys(&router, case, &format!("{defined}/")).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a schema-only definition writes no object, got {keys:?}"
        );
        let (read_id, _) = run_ok(
            &router,
            case,
            &format!("SELECT * FROM {DATABASE}.{defined}"),
        )
        .await;
        let (_, read_rows) = results(&router, case, &read_id).await;
        // The one row a read of an empty table answers is the column-label row every DML
        // result set opens with.
        assert_eq!(
            read_rows.len(),
            1,
            "case {case:?}: expected no data rows under the labels, got {read_rows:?}"
        );
    }

    // A location that ALREADY holds objects is refused as a query, and no table is left
    // behind.
    let (_, refused) = run(
        &router,
        "a location that already holds objects",
        &format!(
            "CREATE TABLE {DATABASE}.empty_occupied WITH (format = 'TEXTFILE', \
             external_location = 's3://{BUCKET}/data/{TABLE}/') AS SELECT 1 AS id WITH NO DATA"
        ),
    )
    .await;
    assert_eq!(
        refused["Status"]["State"].as_str(),
        Some(QUERY_STATE_FAILED),
        "case a location that already holds objects: expected a failed query, got {refused}"
    );
    let reported = refused["Status"]["AthenaError"]["ErrorMessage"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        reported.contains("HIVE_PATH_ALREADY_EXISTS"),
        "case a location that already holds objects: expected the path-exists class, got \
         {reported:?}"
    );
    let (status, answer) = call(
        &router,
        "glue",
        "AWSGlue",
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": "empty_occupied" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a location that already holds objects: no table may be registered, got {status} \
         with {answer}"
    );

    // A database the catalog holds nothing for registers no table either, and the failure is
    // the catalog's own rather than a diagnostic of the engine's SQL dialect.
    let (_, absent) = run(
        &router,
        "a database the catalog does not hold",
        "CREATE TABLE absent_db_of_this_suite.t AS SELECT 1 AS id WITH NO DATA",
    )
    .await;
    assert_eq!(
        absent["Status"]["State"].as_str(),
        Some(QUERY_STATE_FAILED),
        "case a database the catalog does not hold: expected a failed query, got {absent}"
    );
    let reported = absent["Status"]["AthenaError"]["ErrorMessage"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !reported.contains("syntax error"),
        "case a database the catalog does not hold: expected the catalog's own refusal, got \
         {reported:?}"
    );
}
