// SPDX-License-Identifier: CC0-1.0

//! A read of a table whose projected partitions live under a PATH TEMPLATE, and what such a
//! table's INJECTED key requires of the statement that reads it.
//!
//! Two rules are under test, and both are about a table whose `projection.enabled` property is
//! on:
//!
//! * WHERE a read of it lists. The property `storage.location.template` says where each
//!   projected partition's objects live, its `${<key>}` placeholders standing for that
//!   partition's values, so a read lists under the literal text in front of the first
//!   placeholder — which the object store matches as a KEY PREFIX, so that text may end inside a
//!   path component (`…/<key>=${<key>}/`) rather than at a directory of its own.
//! * WHAT the statement has to say about a key of the INJECTED type. Such a key is declared with
//!   no values at all ("the values are provided in the query itself"), so nothing enumerates its
//!   partitions: Athena resolves the value the statement's own predicate FIXES the key to into
//!   the template and reads exactly that partition. A statement that fixes none, or whose
//!   predicate on the key states something no value can be read from, addresses no partition and
//!   is refused — `CONSTRAINT_VIOLATION`, in the caller's own error category, having gone through
//!   no data at all.
//!
//! The suite is a TABLE whose rows differ along what the predicate says about the injected key:
//! an equality against a literal, a membership of a list, an equality against an expression over
//! literals only, an equality beside a second term on another column, a value no object carries,
//! no condition at all, a condition on another column alone, a pattern match and an inequality.
//! A second table, whose key is an ENUM rather than injected, is read under the same shape of
//! template — the listing rule is the template's, not the injected type's.
//!
//! Every table and object is created over the real wire of the service that owns it — the tables
//! over Glue's own `CreateTable`, the way a client registers a projected table — and every Athena
//! call goes through the same `MultiServiceRouter` the emulator boots.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket the tables below keep their data in.
const BUCKET: &str = "athena-injected-projection";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-injected-projection/results/";

/// The database the tables below are registered in.
const DATABASE: &str = "injected_projection";

/// The injected-projection table of the suite.
const EVENTS: &str = "events";

/// Its partition key, whose values the statement supplies.
const TENANT: &str = "tenant";

/// The table whose projected key is an ENUM, read under the same shape of template.
const REGIONS: &str = "regions";

/// How long a poll waits for a started query to settle. Generous: what is asserted is the state
/// the execution reaches, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `AthenaError$ErrorCategory` of a failure the caller's own statement is the cause of:
/// "1 - System, 2 - User, 3 - Other".
const ERROR_CATEGORY_USER: i64 = 2;

/// The `AthenaError$ErrorType` the refusal below carries.
const ERROR_TYPE: i64 = 1100;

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
    crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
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

/// One Athena call that must answer 200.
async fn athena_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request =
        crate::harness::athena_request(crate::harness::ACCOUNT_ACCESS_KEY_ID, operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One Glue call that must answer 200.
async fn glue_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = crate::harness::aws_json_request("glue", "AWSGlue", operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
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

/// The `QueryExecution` of `id` once it is TERMINAL, polled until it is or [`SETTLE_DEADLINE`]
/// passes — what is waited for is the condition and never a fixed time.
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

/// The data rows of the result set of `id`, each cell as the text it was reported as.
async fn result_rows(router: &MultiServiceRouter, case: &str, id: &str) -> Vec<Vec<Option<String>>> {
    let results = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    results["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        // The first row of a DML result set's first page is the column labels.
        .skip(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// One object the suite writes, and the partition its path names.
struct Stored {
    /// Its key under the bucket.
    key: &'static str,
    /// Its bytes, one `id` per line.
    body: &'static str,
}

/// The objects under the injected-projection table: three tenants, written where a delivery
/// stream that partitions by a key from the record writes them.
const EVENT_OBJECTS: &[Stored] = &[
    Stored {
        key: "events/tenant=tenant-north/part-0",
        body: "north-1\n",
    },
    Stored {
        key: "events/tenant=tenant-north/part-1",
        body: "north-2\n",
    },
    Stored {
        key: "events/tenant=tenant-south/part-0",
        body: "south-1\n",
    },
    Stored {
        key: "events/tenant=tenant-east/part-0",
        body: "east-1\n",
    },
];

/// What a read must answer with.
enum Answer {
    /// It SUCCEEDED and reported exactly these ids, in `id` order.
    Rows(&'static [&'static str]),
    /// It FAILED on the injected key's own constraint. `true` where the statement DID write a
    /// predicate on that key which no partition can be read from, which the message says so of.
    Refused {
        /// Whether the refusal names the predicates it could not convert.
        provided: bool,
    },
}

/// One read under test: what the row is, the predicate it writes, and what it must answer.
struct Read {
    /// What the row is.
    case: &'static str,
    /// The `WHERE` clause, written as it is submitted, or the empty text for a read with none.
    predicate: &'static str,
    /// The partition values the read ADDRESSES, whose objects are the data it goes through — a
    /// term on another column keeps rows and narrows no object.
    addressed: &'static [&'static str],
    /// What the read must answer with.
    answer: Answer,
}

/// The reads: one row per thing a predicate says about an injected projected key.
fn reads() -> Vec<Read> {
    vec![
        Read {
            case: "a static equality against a literal",
            predicate: "WHERE tenant = 'tenant-north'",
            addressed: &["tenant-north"],
            answer: Answer::Rows(&["north-1", "north-2"]),
        },
        Read {
            case: "the same, naming the other tenant",
            predicate: "WHERE tenant = 'tenant-south'",
            addressed: &["tenant-south"],
            answer: Answer::Rows(&["south-1"]),
        },
        Read {
            case: "a membership of a list of literals",
            predicate: "WHERE tenant IN ('tenant-north', 'tenant-south')",
            addressed: &["tenant-north", "tenant-south"],
            answer: Answer::Rows(&["north-1", "north-2", "south-1"]),
        },
        Read {
            case: "an equality against an expression over literals only",
            predicate: "WHERE tenant = lower('TENANT-SOUTH')",
            addressed: &["tenant-south"],
            answer: Answer::Rows(&["south-1"]),
        },
        Read {
            case: "a static equality beside a term on another column",
            predicate: "WHERE tenant = 'tenant-north' AND id = 'north-2'",
            addressed: &["tenant-north"],
            answer: Answer::Rows(&["north-2"]),
        },
        Read {
            case: "a static equality on a value no object carries",
            predicate: "WHERE tenant = 'tenant-west'",
            addressed: &[],
            answer: Answer::Rows(&[]),
        },
        Read {
            case: "no predicate at all",
            predicate: "",
            addressed: &[],
            answer: Answer::Refused { provided: false },
        },
        Read {
            case: "a predicate on another column alone",
            predicate: "WHERE id = 'north-1'",
            addressed: &[],
            answer: Answer::Refused { provided: false },
        },
        Read {
            case: "a pattern match on the injected key",
            predicate: "WHERE tenant LIKE 'tenant-n%'",
            addressed: &[],
            answer: Answer::Refused { provided: true },
        },
        Read {
            case: "a comparison on it that is no equality",
            predicate: "WHERE tenant > 'tenant-a'",
            addressed: &[],
            answer: Answer::Refused { provided: true },
        },
        Read {
            case: "an equality against another column's value",
            predicate: "WHERE tenant = id",
            addressed: &[],
            answer: Answer::Refused { provided: true },
        },
    ]
}

/// The message Athena refuses such a read with, as it words it: the `CONSTRAINT_VIOLATION`
/// class, the sentence naming what the clause must contain with the column the table declares
/// written into it, and — where the statement wrote predicates on that column that no partition
/// can be read from — the sentence saying so after it.
fn refusal(column: &str, provided: bool) -> String {
    let mut message = format!(
        "CONSTRAINT_VIOLATION: For the injected projected partition column {column}, the WHERE \
         clause must contain only static equality conditions, and at least one such condition \
         must be present."
    );
    if provided {
        message.push_str(" Predicates provided cannot be converted to a valid partition.");
    }
    message
}

/// The `TableInput` of a projected table: its data column, its partition key, where it lives and
/// the projection properties it declares.
fn table_input(table: &str, key: &str, properties: Value) -> Value {
    json!({
        "Name": table,
        "TableType": "EXTERNAL_TABLE",
        "PartitionKeys": [{ "Name": key, "Type": "string" }],
        "Parameters": properties,
        "StorageDescriptor": {
            "Columns": [{ "Name": "id", "Type": "string" }],
            "Location": format!("s3://{BUCKET}/{table}/"),
            "InputFormat": "org.apache.hadoop.mapred.TextInputFormat",
            "OutputFormat":
                "org.apache.hadoop.hive.ql.io.HiveIgnoreKeyTextOutputFormat",
            "SerdeInfo": {
                "SerializationLibrary": "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe",
                "Parameters": { "field.delim": "," }
            }
        }
    })
}

/// Register the database and both tables, and write every object the suite reads.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    s3_put(&router, "setup", &format!("/{BUCKET}"), "").await;
    for stored in EVENT_OBJECTS {
        s3_put(
            &router,
            "setup",
            &format!("/{BUCKET}/{}", stored.key),
            stored.body,
        )
        .await;
    }
    // The ENUM-keyed table's objects: one value the list carries, one it does not.
    s3_put(
        &router,
        "setup",
        &format!("/{BUCKET}/{REGIONS}/region=eu/part-0"),
        "eu-1\n",
    )
    .await;
    s3_put(
        &router,
        "setup",
        &format!("/{BUCKET}/{REGIONS}/region=ap/part-0"),
        "ap-1\n",
    )
    .await;
    glue_ok(
        &router,
        "setup",
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    // The property names are Athena's own partition-projection properties:
    // `projection.enabled`, `projection.<key>.type`, `.values` and `storage.location.template`.
    glue_ok(
        &router,
        "setup",
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": table_input(EVENTS, TENANT, json!({
                "projection.enabled": "true",
                "projection.tenant.type": "injected",
                "storage.location.template":
                    format!("s3://{BUCKET}/{EVENTS}/{TENANT}=${{{TENANT}}}/"),
            })),
        }),
    )
    .await;
    glue_ok(
        &router,
        "setup",
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": table_input(REGIONS, "region", json!({
                "projection.enabled": "true",
                "projection.region.type": "enum",
                "projection.region.values": "eu,us",
                "storage.location.template":
                    format!("s3://{BUCKET}/{REGIONS}/region=${{region}}/"),
            })),
        }),
    )
    .await;
    router
}

/// A read of an injected projected partition answers the rows under the prefix its predicate
/// resolves, and a read that resolves none is refused.
#[tokio::test]
async fn an_injected_projected_partition_is_read_through_the_value_the_predicate_fixes() {
    let router = seeded().await;

    for read in reads() {
        let sql = format!(
            "SELECT id FROM \"{DATABASE}\".\"{EVENTS}\" {} ORDER BY id",
            read.predicate
        );
        let id = start(&router, read.case, &sql).await;
        let execution = settled(&router, read.case, &id).await;
        let status = execution["Status"].clone();
        let scanned = execution["Statistics"]["DataScannedInBytes"]
            .as_i64()
            .unwrap_or(-1);
        match read.answer {
            Answer::Rows(expected) => {
                assert_eq!(
                    status["State"].as_str(),
                    Some(QUERY_STATE_SUCCEEDED),
                    "case {:?}: {sql} must succeed, got {status}",
                    read.case
                );
                let rows = result_rows(&router, read.case, &id).await;
                let reported: Vec<String> = rows
                    .iter()
                    .map(|row| row.first().cloned().flatten().unwrap_or_default())
                    .collect();
                assert_eq!(
                    reported, expected,
                    "case {:?}: expected the rows {expected:?}, got {reported:?}",
                    read.case
                );
                // What the read went through is the objects of the partitions it addressed,
                // and nothing else under the template.
                let addressed: i64 = EVENT_OBJECTS
                    .iter()
                    .filter(|stored| {
                        read.addressed
                            .iter()
                            .any(|value| stored.key.contains(&format!("{TENANT}={value}/")))
                    })
                    .map(|stored| i64::try_from(stored.body.len()).unwrap_or(i64::MAX))
                    .sum();
                assert_eq!(
                    scanned, addressed,
                    "case {:?}: expected the {addressed} bytes of the addressed partitions, \
                     got {scanned}",
                    read.case
                );
            }
            Answer::Refused { provided } => {
                let expected = refusal(TENANT, provided);
                assert_eq!(
                    status["State"].as_str(),
                    Some(QUERY_STATE_FAILED),
                    "case {:?}: {sql} must be refused, got {status}",
                    read.case
                );
                assert_eq!(
                    status["AthenaError"]["ErrorMessage"].as_str(),
                    Some(expected.as_str()),
                    "case {:?}: expected the message {expected:?}, got {status}",
                    read.case
                );
                assert_eq!(
                    status["AthenaError"]["ErrorCategory"].as_i64(),
                    Some(ERROR_CATEGORY_USER),
                    "case {:?}: expected error category {ERROR_CATEGORY_USER}, got {status}",
                    read.case
                );
                assert_eq!(
                    status["AthenaError"]["ErrorType"].as_i64(),
                    Some(ERROR_TYPE),
                    "case {:?}: expected error type {ERROR_TYPE}, got {status}",
                    read.case
                );
                assert_eq!(
                    scanned, 0,
                    "case {:?}: a refused read goes through no data, got {scanned} bytes",
                    read.case
                );
            }
        }
    }
}

/// The LISTING rule is the template's own: a table whose projected key declares values of its
/// own is read under the same mid-component template, with no predicate required of the
/// statement and the values the projection excludes left out.
#[tokio::test]
async fn a_templated_projection_reads_under_the_literal_prefix_of_its_template() {
    let case = "an enum-keyed projection under a mid-component template";
    let router = seeded().await;

    let sql = format!("SELECT id, region FROM \"{DATABASE}\".\"{REGIONS}\" ORDER BY id");
    let id = start(&router, case, &sql).await;
    let execution = settled(&router, case, &id).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {execution}"
    );
    let rows = result_rows(&router, case, &id).await;
    assert_eq!(
        rows,
        vec![vec![Some("eu-1".to_string()), Some("eu".to_string())]],
        "case {case:?}: expected the row of the one value the list carries, got {rows:?}"
    );
    assert_eq!(
        execution["Statistics"]["DataScannedInBytes"].as_i64(),
        Some(i64::try_from("eu-1\n".len()).unwrap_or(i64::MAX)),
        "case {case:?}: expected the bytes of that one object, got {execution}"
    );
}
