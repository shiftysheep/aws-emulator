// SPDX-License-Identifier: CC0-1.0

//! The METADATA TABLES of a Data Catalog table of the ICEBERG open table format, driven end to
//! end over the same router the emulator boots.
//!
//! THE RULE UNDER TEST: a relation written `<table>$<name>` against a table of that format names
//! that table's METADATA TABLE of that name and reports what the table's own metadata states
//! about it, rather than being resolved as a table of the catalog. So `"<table>$partitions"`
//! reports one row per partition the table's current snapshot holds — the `partition` structure
//! whose fields are the fields of the table's partition spec, each named and TYPED by the
//! transform that produced it (a `day()` field being a date), beside the records, the data files
//! and the bytes that partition holds — and `"<table>$history"` one row per snapshot the table
//! has reached.
//!
//! Which partition a row belongs to is the value the spec's transform gives it, so the rows of a
//! write are grouped by those values and each group becomes one data file of that partition: the
//! record count of a partition is the number of rows the table holds in it.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: which transform
//! the table is partitioned by, how many partitions the same three records fall into, the type
//! the partition field carries, and a table that partitions nothing at all.
//!
//! Nothing here reads the metadata by hand: the rows come back through `SELECT` over the metadata
//! table itself, so what is asserted is what a client of Athena sees.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket every table here keeps its objects in.
const BUCKET: &str = "athena-iceberg-metadata-tables";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-iceberg-metadata-tables/results/";

/// The database every table here lives in.
const DATABASE: &str = "iceberg_metadata_tables";

/// The records every table here takes, as the `(id, ts)` values one `INSERT` writes: two of them
/// fall on one UTC day — the second at the last half-minute of it — and the third on the next.
const RECORDS: &[(&str, &str)] = &[
    ("r-1", "2024-04-18 08:15:00"),
    ("r-2", "2024-04-18 23:59:30"),
    ("r-3", "2024-04-19 00:00:45"),
];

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

/// One call to `service`, and its HTTP status and parsed body.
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
async fn athena_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answer) = call(router, "athena", "AmazonAthena", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} must answer 200, got {status} with {answer}"
    );
    answer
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
    let (status, answer) = call(
        router,
        "glue",
        "AWSGlue",
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateDatabase must answer 200, got {status} with {answer}"
    );
}

/// Poll `id` until its execution is terminal, and answer the whole `QueryExecution` view.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = athena_ok(
            router,
            case,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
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

/// Submit `sql` and answer its settled execution.
async fn executed(router: &MultiServiceRouter, case: &str, sql: &str) -> (String, Value) {
    let answer = athena_ok(
        router,
        case,
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": DATABASE, "Catalog": "awsdatacatalog" },
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    let id = answer["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
        .to_string();
    let execution = settled(router, case, &id).await;
    (id, execution)
}

/// Run `sql` to completion, require it to settle SUCCEEDED, and answer its execution id.
async fn ran(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
    let (id, execution) = executed(router, case, sql).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {}",
        execution["Status"]
    );
    id
}

/// Run `sql` to completion and answer its data rows: one entry per row, each cell `None` where
/// the datum carries no value and `Some(text)` otherwise.
async fn rows_of(router: &MultiServiceRouter, case: &str, sql: &str) -> Vec<Vec<Option<String>>> {
    let id = ran(router, case, sql).await;
    let body = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    body["ResultSet"]["Rows"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        // The first row of a result set's first page is the column labels.
        .skip(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(|datum| {
                    datum["VarCharValue"]
                        .as_str()
                        .map(::std::string::ToString::to_string)
                })
                .collect()
        })
        .collect()
}

/// Define the table `table`, partitioned as `clause` writes it, and write [`RECORDS`] into it.
async fn given_table(router: &MultiServiceRouter, case: &str, table: &str, clause: &str) {
    let location = format!("s3://{BUCKET}/{table}/");
    let partitioned = if clause.is_empty() {
        String::new()
    } else {
        format!("PARTITIONED BY ({clause}) ")
    };
    ran(
        router,
        case,
        &format!(
            "CREATE TABLE {table} (id string, ts timestamp) {partitioned}LOCATION \
             '{location}' TBLPROPERTIES ('table_type'='ICEBERG')"
        ),
    )
    .await;
    let values: Vec<String> = RECORDS
        .iter()
        .map(|(id, ts)| format!("('{id}', '{ts}')"))
        .collect();
    ran(
        router,
        case,
        &format!("INSERT INTO {table} VALUES {}", values.join(", ")),
    )
    .await;
}

/// One row of the table: how the table is partitioned, and what its `$partitions` must report.
struct PartitionedTable {
    /// What this row is about.
    case: &'static str,
    /// The table the statements define.
    table: &'static str,
    /// The entries of its `PARTITIONED BY` clause, as written — empty for a table that
    /// partitions nothing.
    clause: &'static str,
    /// The field of the partition structure the metadata table reports, as the spec names it.
    field: &'static str,
    /// The rows `$partitions` must report, each as the partition's value, the type that value
    /// has and the records and data files the partition holds.
    partitions: &'static [(&'static str, &'static str, &'static str, &'static str)],
}

/// The tables: one row per shape of partition spec.
fn cases() -> Vec<PartitionedTable> {
    vec![
        PartitionedTable {
            case: "a day transform, the recorded form",
            table: "readings",
            clause: "day(ts)",
            field: "ts_day",
            // The two records of 18 April fall in one partition and the one of 19 April in
            // another, each partition holding the one data file its rows were written as.
            partitions: &[
                ("2024-04-18", "date", "2", "1"),
                ("2024-04-19", "date", "1", "1"),
            ],
        },
        PartitionedTable {
            case: "an hour transform, which splits the same records three ways",
            table: "hourly",
            clause: "hour(ts)",
            field: "ts_hour",
            // Hours from the epoch: 2024-04-18T08, 2024-04-18T23 and 2024-04-19T00.
            partitions: &[
                ("475952", "integer", "1", "1"),
                ("475967", "integer", "1", "1"),
                ("475968", "integer", "1", "1"),
            ],
        },
        PartitionedTable {
            case: "a month transform, which puts every record in one partition",
            table: "monthly",
            clause: "month(ts)",
            field: "ts_month",
            // Months from 1970-01: April 2024 is (2024 - 1970) * 12 + 4 - 1.
            partitions: &[("651", "integer", "3", "1")],
        },
        PartitionedTable {
            case: "a truncating transform over the table's own text column",
            table: "by_id",
            clause: "truncate(id, 3)",
            field: "id_trunc",
            partitions: &[
                ("r-1", "varchar", "1", "1"),
                ("r-2", "varchar", "1", "1"),
                ("r-3", "varchar", "1", "1"),
            ],
        },
    ]
}

/// RULE: `"<table>$partitions"` reports one row per partition the table's current snapshot
/// holds, with the partition structure the table's spec declares and what that partition holds.
#[::tokio::test]
async fn a_partitions_metadata_table_reports_the_partitions_the_table_holds() {
    let router = emulator();
    given_bucket_and_database(&router, "iceberg metadata tables").await;

    for case in cases() {
        given_table(&router, case.case, case.table, case.clause).await;
        let rows = rows_of(
            &router,
            case.case,
            &format!(
                "SELECT CAST(partition.{field} AS varchar), typeof(partition.{field}), \
                 record_count, file_count FROM \"{table}$partitions\"",
                field = case.field,
                table = case.table
            ),
        )
        .await;
        let expected: Vec<Vec<Option<String>>> = case
            .partitions
            .iter()
            .map(|(value, reported, records, files)| {
                vec![
                    Some((*value).to_string()),
                    Some((*reported).to_string()),
                    Some((*records).to_string()),
                    Some((*files).to_string()),
                ]
            })
            .collect();
        assert_eq!(
            rows, expected,
            "case {:?}: expected the partitions {expected:?}, got {rows:?}",
            case.case
        );

        // Every record the table holds is in one of those partitions, and nothing else: the
        // partitions' record counts add up to the rows the table answers.
        let counted = rows_of(
            &router,
            case.case,
            &format!("SELECT count(*) FROM {}", case.table),
        )
        .await;
        let held: i64 = case
            .partitions
            .iter()
            .filter_map(|(_, _, records, _)| records.parse::<i64>().ok())
            .sum();
        assert_eq!(
            counted,
            vec![vec![Some(held.to_string())]],
            "case {:?}: expected the table to hold {held} records, got {counted:?}",
            case.case
        );
    }
}

/// RULE: a table that partitions NOTHING reports no partition structure at all — there is none
/// — and one row for what its data files hold; and `$history` reports the snapshots the table
/// has reached, each marked as one the table's current state descends from.
#[::tokio::test]
async fn the_metadata_tables_of_a_table_that_partitions_nothing() {
    let case = "a table that partitions nothing";
    let router = emulator();
    given_bucket_and_database(&router, case).await;
    given_table(&router, case, "flat", "").await;

    let rows = rows_of(
        &router,
        case,
        "SELECT record_count, file_count FROM \"flat$partitions\"",
    )
    .await;
    assert_eq!(
        rows,
        vec![vec![Some("3".to_string()), Some("1".to_string())]],
        "case {case:?}: expected one row holding every record, got {rows:?}"
    );

    // One commit: the create minted the table and the insert committed its rows, so the table
    // has reached exactly one snapshot and its current state descends from it.
    let history = rows_of(
        &router,
        case,
        "SELECT snapshot_id, parent_id, is_current_ancestor FROM \"flat$history\"",
    )
    .await;
    assert_eq!(
        history.len(),
        1,
        "case {case:?}: expected one snapshot in the history, got {history:?}"
    );
    let row = history.first().cloned().unwrap_or_default();
    assert!(
        row.first().cloned().flatten().is_some(),
        "case {case:?}: a history row names its snapshot, got {row:?}"
    );
    assert_eq!(
        row.get(1).cloned().flatten(),
        None,
        "case {case:?}: the first commit of a table follows no snapshot, got {row:?}"
    );
    assert_eq!(
        row.get(2).cloned().flatten(),
        Some("true".to_string()),
        "case {case:?}: the current snapshot descends from itself, got {row:?}"
    );
}

/// RULE: the metadata tables are the metadata of a table of an OPEN TABLE FORMAT; a `$` suffix
/// over a name the catalog holds no such table for addresses no relation at all, which is the
/// catalog's own not-found refusal.
#[::tokio::test]
async fn a_metadata_suffix_over_no_such_table_is_not_found() {
    let case = "a metadata suffix over a name the catalog holds nothing for";
    let router = emulator();
    given_bucket_and_database(&router, case).await;

    let (_, execution) = executed(
        &router,
        case,
        "SELECT record_count FROM \"absent$partitions\"",
    )
    .await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_FAILED),
        "case {case:?}: expected the read to fail, got {}",
        execution["Status"]
    );
    let message = execution["Status"]["AthenaError"]["ErrorMessage"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        message.contains("TABLE_NOT_FOUND") && message.contains("absent$partitions"),
        "case {case:?}: expected the not-found refusal naming the relation, got {message:?}"
    );
}
