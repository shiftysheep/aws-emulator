// SPDX-License-Identifier: CC0-1.0

//! How Athena RENDERS the answer of a `SHOW TBLPROPERTIES` that NARROWS itself to one named
//! property.
//!
//! The rule under test, from the recorded behaviour of the statement (the Smithy model
//! describes the result envelope — `ResultSet.Rows` of `Datum.VarCharValue` — and says
//! nothing about how a DDL statement renders its answer):
//!
//! * `SHOW TBLPROPERTIES <table> ('<property>')` answers exactly one row of exactly one value,
//!   and that value is the property's own name, a single TAB, and the value the Data Catalog
//!   records for that property on that table — never the bare value, which would leave the
//!   reader of the answer nothing to key it by, and never a second column or a label row.
//!   A property the table carries no value for is the engine's sentence about it instead.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: the form of
//! the property's name (dotted, underscored, plain), the form of its value (a flag, a number,
//! text with spaces, text carrying the separator's own neighbours, and no value at all),
//! which table the property is read from — two tables carry one name with different values —
//! and whether the table carries the named property at all. The recorded case, a flag read
//! off a table a `UpdateTable` had just added it to, is one row among them.
//!
//! Every database, table and property is written over AWS Glue's own wire, and every
//! statement goes through the same `MultiServiceRouter` the emulator boots.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The bucket the tables below are located in, and the one their results are written to.
const BUCKET: &str = "athena-table-properties";

/// Where the statements write their results.
const OUTPUT_LOCATION: &str = "s3://athena-table-properties/results/";

/// The database the tables below are registered in.
const DATABASE: &str = "table_property_db";

/// The table that carries every property of the table below.
const CARRYING_TABLE: &str = "zones";

/// A second table, carrying one of the same property NAMES with a value of its own — so what
/// is reported is read off the table the statement names.
const OTHER_TABLE: &str = "regions";

/// The separator the answer joins a property's name and its value with.
const SEPARATOR: char = '\t';

/// How long a poll waits for a started statement to settle. Generous: what is asserted is the
/// state the execution reaches, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Athena and Glue mounted on ONE engine, the way the router mounts every service: the
/// properties Glue holds are the properties Athena reports.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    // Athena verifies the resolved output location before it accepts a submission, so the
    // bucket it names is held before the first statement runs.
    crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        engine,
    ));
    router
}

/// One Athena call that must answer 200.
async fn athena_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = crate::harness::call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One Glue call that must answer 200.
async fn glue_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let response = router
        .dispatch(crate::harness::aws_json_request(
            "glue", "AWSGlue", operation, body,
        ))
        .await;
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

/// Run `sql` to a terminal state and answer the rows it reported, each row as the text of
/// each of its values.
///
/// The statement is one the catalog itself answers, so its first row is an answer row rather
/// than the column-label row Athena puts in front of a query's data rows.
async fn property_rows(
    router: &MultiServiceRouter,
    case: &str,
    sql: &str,
) -> Vec<Vec<Option<String>>> {
    let started = athena_ok(
        router,
        case,
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": DATABASE, "Catalog": "AwsDataCatalog" },
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    let id = started["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {started}"))
        .to_string();
    // The completion is owed a span after the submit, so what is waited for is the CONDITION
    // and never a fixed time.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let state = loop {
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
            break state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {sql} never reached a terminal state, last saw {state:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        state, QUERY_STATE_SUCCEEDED,
        "case {case:?}: {sql} must succeed, got {state:?}"
    );
    let body = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 200 }),
    )
    .await;
    body["ResultSet"]["Rows"]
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
        .collect()
}

/// Register `table` in the suite's database, carrying `properties` as its table parameters.
async fn given_table(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    properties: &[(&str, &str)],
) {
    glue_ok(
        router,
        case,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": table,
                "TableType": "EXTERNAL_TABLE",
                "Parameters": parameters(properties),
                "StorageDescriptor": {
                    "Location": format!("s3://{BUCKET}/data/{table}/"),
                    "Columns": [ { "Name": "zone", "Type": "string" } ],
                    "SerdeInfo": {
                        "SerializationLibrary":
                            "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe",
                    },
                },
            },
        }),
    )
    .await;
}

/// One stored parameter mapping, as a Glue `TableInput` carries it.
fn parameters(properties: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (name, value) in properties {
        map.insert((*name).to_string(), json!(value));
    }
    Value::Object(map)
}

/// The properties [`CARRYING_TABLE`] is registered with.
///
/// The rows differ along the form of the NAME (dotted, underscored, plain) and the form of the
/// VALUE (a flag, a number, text with spaces, text whose own characters neighbour a
/// separator, and no value at all).
const CARRIED: [(&str, &str); 6] = [
    ("read_restored_glacier_objects", "true"),
    ("classification", "csv"),
    ("skip.header.line.count", "1"),
    ("comment", "zones of the western region"),
    ("projection.zone.range", "1,12"),
    ("blank_marker", ""),
];

/// The properties [`OTHER_TABLE`] is registered with: one NAME the carrying table also holds,
/// with a value of its own.
const OTHER_CARRIED: [(&str, &str); 1] = [("classification", "parquet")];

/// RULE: a `SHOW TBLPROPERTIES <table> ('<property>')` answers ONE row of ONE value, holding
/// the property's name, a single TAB and the value the catalog records for that property on
/// that table.
#[tokio::test]
async fn a_narrowed_table_property_report_answers_the_name_tab_the_value() {
    let router = emulator();
    glue_ok(
        &router,
        "setup",
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    given_table(&router, "setup", CARRYING_TABLE, &CARRIED).await;
    given_table(&router, "setup", OTHER_TABLE, &OTHER_CARRIED).await;

    let mut cases: Vec<(&str, &str, &str)> = CARRIED
        .iter()
        .map(|(name, value)| (CARRYING_TABLE, *name, *value))
        .collect();
    cases.extend(
        OTHER_CARRIED
            .iter()
            .map(|(name, value)| (OTHER_TABLE, *name, *value)),
    );

    for (table, property, value) in cases {
        let case = format!("{property} of {table}");
        let rows = property_rows(
            &router,
            &case,
            &format!("SHOW TBLPROPERTIES `{DATABASE}`.`{table}` ('{property}')"),
        )
        .await;
        let expected = vec![vec![Some(format!("{property}{SEPARATOR}{value}"))]];
        assert_eq!(
            rows, expected,
            "case {case:?}: expected the one row {expected:?}, got {rows:?}"
        );
        // The pair IS the row: a reader splitting the one value on the separator reads the
        // name it asked for and the value the catalog holds.
        let reported = rows[0][0].clone().unwrap_or_default();
        let split: Vec<&str> = reported.splitn(2, SEPARATOR).collect();
        assert_eq!(
            split,
            vec![property, value],
            "case {case:?}: expected the name and the value around one separator, \
             got {reported:?}"
        );
    }
}

/// RULE (the same one, where the table carries no such property): the answer is the engine's
/// sentence about the property instead, as its one value.
#[tokio::test]
async fn a_property_a_table_does_not_carry_answers_the_engines_sentence() {
    let router = emulator();
    glue_ok(
        &router,
        "setup",
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    given_table(&router, "setup", OTHER_TABLE, &OTHER_CARRIED).await;

    // The rows differ along the form of the name asked for, none of which the table carries.
    for property in [
        "read_restored_glacier_objects",
        "skip.header.line.count",
        "blank_marker",
    ] {
        let case = format!("{property}, which {OTHER_TABLE} does not carry");
        let rows = property_rows(
            &router,
            &case,
            &format!("SHOW TBLPROPERTIES `{DATABASE}`.`{OTHER_TABLE}` ('{property}')"),
        )
        .await;
        let expected = vec![vec![Some(format!(
            "Table {OTHER_TABLE} does not have property: {property}"
        ))]];
        assert_eq!(
            rows, expected,
            "case {case:?}: expected the one row {expected:?}, got {rows:?}"
        );
    }
}

/// One row of the update table: what the update writes, and the property the narrowed report
/// must then answer with.
struct Update {
    /// What the row is.
    case: &'static str,
    /// The whole parameter mapping the update writes.
    written: &'static [(&'static str, &'static str)],
    /// The property the report narrows to.
    property: &'static str,
    /// The value it must then report for it.
    value: &'static str,
}

/// RULE (the recorded path): the value reported is the one the catalog holds NOW, so a
/// property an update added or changed is reported with the value that update wrote.
#[tokio::test]
async fn a_narrowed_report_reads_the_value_the_catalog_holds_now() {
    let router = emulator();
    glue_ok(
        &router,
        "setup",
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    given_table(
        &router,
        "setup",
        CARRYING_TABLE,
        &[("classification", "csv")],
    )
    .await;

    // The rows differ along what the update does to the property: adds it, changes it, and
    // leaves it as it was.
    let updates: [Update; 3] = [
        Update {
            case: "a property the update adds",
            written: &[
                ("classification", "csv"),
                ("read_restored_glacier_objects", "true"),
            ],
            property: "read_restored_glacier_objects",
            value: "true",
        },
        Update {
            case: "a property the update changes",
            written: &[
                ("classification", "parquet"),
                ("read_restored_glacier_objects", "true"),
            ],
            property: "classification",
            value: "parquet",
        },
        Update {
            case: "a property the update leaves as it was",
            written: &[
                ("classification", "parquet"),
                ("read_restored_glacier_objects", "true"),
            ],
            property: "read_restored_glacier_objects",
            value: "true",
        },
    ];

    for Update {
        case,
        written,
        property,
        value,
    } in updates
    {
        glue_ok(
            &router,
            case,
            "UpdateTable",
            &json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": CARRYING_TABLE,
                    "TableType": "EXTERNAL_TABLE",
                    "Parameters": parameters(written),
                    "StorageDescriptor": {
                        "Location": format!("s3://{BUCKET}/data/{CARRYING_TABLE}/"),
                        "Columns": [ { "Name": "zone", "Type": "string" } ],
                        "SerdeInfo": {
                            "SerializationLibrary":
                                "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe",
                        },
                    },
                },
            }),
        )
        .await;
        let rows = property_rows(
            &router,
            case,
            &format!("SHOW TBLPROPERTIES `{DATABASE}`.`{CARRYING_TABLE}` ('{property}')"),
        )
        .await;
        let expected = vec![vec![Some(format!("{property}{SEPARATOR}{value}"))]];
        assert_eq!(
            rows, expected,
            "case {case:?}: expected the one row {expected:?}, got {rows:?}"
        );
    }
}
