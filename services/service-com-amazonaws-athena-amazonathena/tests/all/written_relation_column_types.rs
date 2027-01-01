// SPDX-License-Identifier: CC0-1.0

//! The TYPE a result column has when the statement WRITES OUT the relation it reads.
//!
//! The rule under test: a result column's `ColumnInfo.Type` is the Athena type of the
//! expression projected, as the statement's own text fixes it — including through a relation
//! the statement writes out (an inline table's rows, a derived query's projection) and through
//! a wildcard standing for that relation's columns — never the storage class the engine held
//! the values in. The same reading answers two more questions about such a type: `typeof`
//! names a CONTAINER with its element type (`array(integer)`, never the bare `array`), and a
//! `CREATE VIEW` whose query projects a column of a type the Data Catalog cannot hold is
//! refused rather than registered.
//!
//! Each table's rows differ along what the rule generalises over: which type the text fixes
//! (boolean, date, the exact-numeric type, a collection, character data, the integer widths),
//! the form the relation is written in (an inline table, a derived query, two of them joined),
//! how the columns are projected (a wildcard, by name, under an aggregate), how many rows the
//! relation holds, and the columns whose type the text fixes NOT at all — which are the ones
//! the values decide, as they were before.
//!
//! Driven over the wire through the same router the emulator boots, so every assertion is
//! about what an SDK client observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_athena_amazonathena::state::{
    QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED,
};

use crate::harness::{call, router, settled, start};

/// Where the statements of this suite write their results: one of the harness's own buckets,
/// so nothing has to be created for them first.
const OUTPUT_LOCATION: &str = "s3://athena-results/written-relations/";

/// The database these statements run in, so they see each other's writes and another suite's
/// do not.
const DATABASE: &str = "written_relation_types";

/// The `StartQueryExecution` body for `sql`.
fn request(sql: &str) -> Value {
    json!({
        "QueryString": sql,
        "QueryExecutionContext": { "Database": DATABASE },
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
    })
}

/// What one column of a result set reports: its type, its precision and its scale.
type ReportedColumn = (String, i64, i64);

/// What `GetQueryResults` reports for the execution `id`: the columns, and the first data row
/// under the label row every such result set opens with.
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
) -> (Vec<ReportedColumn>, Vec<Option<String>>) {
    let (status, body) = call(
        router,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body:?}"
    );
    let columns = body["ResultSet"]["ResultSetMetadata"]["ColumnInfo"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|column| {
            (
                column["Type"].as_str().unwrap_or_default().to_string(),
                column["Precision"].as_i64().unwrap_or_default(),
                column["Scale"].as_i64().unwrap_or_default(),
            )
        })
        .collect();
    let row = body["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .get(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    (columns, row)
}

/// Run `sql` to a terminal state and answer the execution it settled as, with its id.
async fn run(router: &MultiServiceRouter, case: &str, sql: &str) -> (String, Value) {
    let id = start(router, &request(sql)).await;
    let execution = settled(router, &id).await;
    assert!(
        !execution["Status"]["State"].is_null(),
        "case {case:?}: the execution must report a state, got {execution:?}"
    );
    (id, execution)
}

/// One row of the typing table.
struct TypeCase {
    /// What the row is about.
    case: &'static str,
    /// The statement submitted.
    sql: &'static str,
    /// The `(Type, Precision, Scale)` each of its columns must report, in projection order.
    columns: &'static [(&'static str, i64, i64)],
    /// The first data row it must answer, each value as the text its datum carries — `None`
    /// for the SQL NULL, which carries no value at all.
    row: &'static [Option<&'static str>],
}

/// The unbounded character type's own maximum length, which is the precision a `varchar`
/// column reports.
const VARCHAR_PRECISION: i64 = 2_147_483_647;

/// The rows: every type the statement's own text fixes for a column of a relation it writes
/// out, read back through the result's column metadata.
fn type_cases() -> Vec<TypeCase> {
    vec![
        TypeCase {
            // The whole reported class in one relation: a typed NULL and a value of that type
            // in the second row, for nine columns at once.
            case: "a typed null and a value of each type, projected through a wildcard",
            sql: "SELECT * FROM (VALUES (0, CAST(NULL AS integer), CAST(NULL AS varchar), \
                  CAST(NULL AS boolean), CAST(NULL AS date), CAST(NULL AS double), \
                  CAST(NULL AS decimal(4,1)), CAST(NULL AS array(integer)), ''), \
                  (1, 7, 'seven', true, DATE '2024-02-29', 2.5, DECIMAL '12.5', \
                  ARRAY[3, 4], 'x')) AS t(k,i,s,b,d,f,m,a,e) ORDER BY k",
            columns: &[
                ("integer", 10, 0),
                ("integer", 10, 0),
                ("varchar", VARCHAR_PRECISION, 0),
                ("boolean", 0, 0),
                ("date", 0, 0),
                ("double", 17, 0),
                ("decimal", 4, 1),
                ("array", 0, 0),
                // The column the two rows write as character LITERALS is typed by them: the
                // longest of `''` and `'x'`, which is one character.
                ("varchar", 1, 0),
            ],
            row: &[
                Some("0"),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(""),
            ],
        },
        TypeCase {
            // The same columns read BY NAME: the type is the column's, not the wildcard's.
            case: "the columns of an inline table read by name",
            sql: "SELECT b, d, a FROM (VALUES (true, DATE '2024-02-29', ARRAY[3, 4])) \
                  AS t(b, d, a)",
            columns: &[("boolean", 0, 0), ("date", 0, 0), ("array", 0, 0)],
            row: &[Some("true"), Some("2024-02-29"), Some("[3, 4]")],
        },
        TypeCase {
            case: "a boolean column of two rows",
            sql: "SELECT * FROM (VALUES (true), (false)) AS t(b)",
            columns: &[("boolean", 0, 0)],
            row: &[Some("true")],
        },
        TypeCase {
            // A DERIVED QUERY rather than an inline table, projected through a wildcard.
            case: "a derived query whose projection types its columns",
            sql: "SELECT * FROM (SELECT CAST(NULL AS boolean) AS b, \
                  CAST('2024-02-29' AS date) AS d) AS t",
            columns: &[("boolean", 0, 0), ("date", 0, 0)],
            row: &[None, Some("2024-02-29")],
        },
        TypeCase {
            // TWO relations, each writing out its own columns: the wildcard projects both, in
            // the order the FROM clause reads them.
            case: "two written relations joined",
            sql: "SELECT * FROM (VALUES (true)) AS t(b) \
                  CROSS JOIN (VALUES (CAST(NULL AS date))) AS u(d)",
            columns: &[("boolean", 0, 0), ("date", 0, 0)],
            row: &[Some("true"), None],
        },
        TypeCase {
            // The exact-numeric type's PRECISION and SCALE: two rows declare it at different
            // precisions, and the column keeps every digit of each.
            case: "an exact-numeric column two rows declare differently",
            sql: "SELECT * FROM (VALUES (CAST(NULL AS decimal(4,1))), (DECIMAL '12.5')) AS t(m)",
            columns: &[("decimal", 4, 1)],
            row: &[None],
        },
        TypeCase {
            // An aggregate whose result type is its ARGUMENT's reads that type off the written
            // relation's column, exactly as it reads it off a stored one.
            case: "an aggregate over a written column",
            sql: "SELECT max(b) AS any_true FROM (VALUES (true), (false)) AS t(b)",
            columns: &[("boolean", 0, 0)],
            row: &[Some("true")],
        },
        TypeCase {
            // A column no row of the relation types: the one the VALUES decide, as before.
            case: "a column the statement's text types in no row at all",
            sql: "SELECT * FROM (VALUES (1), (2)) AS t(n) ORDER BY n",
            columns: &[("integer", 10, 0)],
            row: &[Some("1")],
        },
        TypeCase {
            // The same, where the values are wider than the 32-bit integer holds.
            case: "an untyped column whose values no 32-bit integer holds",
            sql: "SELECT * FROM (VALUES (4294967296)) AS t(n)",
            columns: &[("bigint", 19, 0)],
            row: &[Some("4294967296")],
        },
        TypeCase {
            // A wildcard over a relation the statement does NOT write out: the columns are
            // typed by what declares them, which is where they were typed before.
            case: "a wildcard over a table the engine declares",
            sql: "SELECT * FROM written_metrics ORDER BY id",
            columns: &[("integer", 10, 0), ("varchar", VARCHAR_PRECISION, 0)],
            row: &[Some("1"), Some("desk")],
        },
    ]
}

/// The table every suite here reads where it reads stored rows rather than written ones.
const SETUP: &[&str] = &[
    "CREATE TABLE written_metrics (id integer, label varchar)",
    "INSERT INTO written_metrics VALUES (1, 'desk'), (2, 'lamp')",
];

/// Run the setup statements in order, and fail the suite if any of them did not succeed.
async fn seed(router: &MultiServiceRouter) {
    for sql in SETUP {
        let (_, execution) = run(router, "setup", sql).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "setup: {sql} must succeed, got {execution:?}"
        );
    }
}

/// RULE: a result column's type is the Athena type of the projected expression as the
/// statement's own text fixes it — through a relation the statement writes out and through a
/// wildcard standing for that relation's columns — and its values are rendered as values of
/// that type.
#[tokio::test]
async fn a_column_of_a_written_relation_reports_the_type_its_own_text_fixes() {
    let router = router();
    seed(&router).await;

    let cases = type_cases();
    // Started first, all of them, so the span a completion is owed after the submit is waited
    // out once rather than once per row.
    let mut started: Vec<(&TypeCase, String)> = Vec::new();
    for case in &cases {
        started.push((case, start(&router, &request(case.sql)).await));
    }

    for (case, id) in &started {
        let name = case.case;
        let execution = settled(&router, id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {name:?}: {} must succeed, got {execution:?}",
            case.sql
        );
        let (columns, row) = reported(&router, name, id).await;
        let expected: Vec<ReportedColumn> = case
            .columns
            .iter()
            .map(|(named, precision, scale)| ((*named).to_string(), *precision, *scale))
            .collect();
        assert_eq!(
            columns, expected,
            "case {name:?}: expected the columns {expected:?}, got {columns:?}"
        );
        let values: Vec<Option<String>> = case
            .row
            .iter()
            .map(|value| value.map(str::to_string))
            .collect();
        assert_eq!(
            row, values,
            "case {name:?}: expected the first row {values:?}, got {row:?}"
        );
    }
}

/// RULE: `typeof` answers the expression's full type name, and a CONTAINER's name carries the
/// type of its elements.
#[tokio::test]
async fn typeof_names_a_container_with_the_type_of_its_elements() {
    let router = router();

    // (case, the statement, the one value it must answer). The rows differ along the element
    // type (both integer widths, character data of a stated length), how the array is written
    // (a fold over a column, an array written out, a reading over another array), the relation
    // the elements come from, and the expressions whose type carries no element at all.
    let cases: Vec<(&str, &str, &str)> = vec![
        (
            "an array a fold built out of integer values",
            "SELECT typeof(array_agg(DISTINCT x)) AS ty FROM (VALUES (1), (1), (2)) AS t(x)",
            "array(integer)",
        ),
        (
            "the same fold over values no 32-bit integer holds",
            "SELECT typeof(array_agg(x)) AS ty FROM (VALUES (4294967296)) AS t(x)",
            "array(bigint)",
        ),
        (
            "the same fold over character values of one length",
            "SELECT typeof(array_agg(x)) AS ty FROM (VALUES ('ab'), ('cd')) AS t(x)",
            "array(varchar(2))",
        ),
        (
            "an array the statement writes out",
            "SELECT typeof(ARRAY[3, 4]) AS ty",
            "array(integer)",
        ),
        (
            "a reading that answers the elements of another array",
            "SELECT typeof(array_sort(array_agg(x))) AS ty FROM (VALUES (1), (2)) AS t(x)",
            "array(integer)",
        ),
        (
            "a column of a written relation, named directly",
            "SELECT typeof(x) AS ty FROM (VALUES (CAST(NULL AS date))) AS t(x)",
            "date",
        ),
        (
            "an expression whose type carries no element at all",
            "SELECT typeof(CAST(1 AS bigint)) AS ty",
            "bigint",
        ),
    ];

    let mut started: Vec<(&str, String)> = Vec::new();
    for (case, sql, _) in &cases {
        started.push((case, start(&router, &request(sql)).await));
    }

    for ((case, sql, expected), (_, id)) in cases.iter().zip(&started) {
        let execution = settled(&router, id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?}: {sql} must succeed, got {execution:?}"
        );
        let (_, row) = reported(&router, case, id).await;
        assert_eq!(
            row,
            vec![Some((*expected).to_string())],
            "case {case:?}: expected {expected:?}, got {row:?}"
        );
    }
}

/// RULE: a `CREATE VIEW` whose query projects a column of a type the Data Catalog cannot hold
/// is refused, naming that column and the type it would have been stored under; a view every
/// column of which the catalog can hold is registered.
#[tokio::test]
async fn a_view_column_of_a_type_the_catalog_cannot_hold_is_refused() {
    let router = router();
    let (_, defined) = run(
        &router,
        "setup",
        &format!("CREATE DATABASE {DATABASE}_views"),
    )
    .await;
    assert_eq!(
        defined["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "setup: the database must be defined, got {defined:?}"
    );

    // (case, the definition, the reason it must be refused with — `None` for a definition that
    // must be registered). The rows differ along which expression gives the view a zoned
    // column, what that column is named, where it stands in the projection, and the variants
    // of the same view the catalog CAN hold.
    let cases: Vec<(&str, String, Option<String>)> = vec![
        (
            "a day truncated out of an ISO 8601 instant, which carries a zone",
            format!(
                "CREATE VIEW {DATABASE}_views.zoned_view AS SELECT \
                 date_trunc('day', from_iso8601_timestamp('2026-12-08T13:45:10Z')) AS ts"
            ),
            Some(
                "Invalid column type for column ts: Unsupported Hive type: \
                 timestamp(3) with time zone"
                    .to_string(),
            ),
        ),
        (
            "the instant the query runs at, under another column name",
            format!(
                "CREATE VIEW {DATABASE}_views.current_view AS SELECT 'x' AS label, \
                 current_timestamp AS observed_at"
            ),
            Some(
                "Invalid column type for column observed_at: Unsupported Hive type: \
                 timestamp(3) with time zone"
                    .to_string(),
            ),
        ),
        (
            "the same instant cast to an unzoned one, which the catalog holds",
            format!(
                "CREATE VIEW {DATABASE}_views.cast_view AS SELECT \
                 CAST(date_trunc('day', from_iso8601_timestamp('2026-12-08T13:45:10Z')) \
                 AS timestamp) AS ts"
            ),
            None,
        ),
        (
            "a view of a calendar day, which the catalog holds",
            format!(
                "CREATE VIEW {DATABASE}_views.dated_view AS SELECT \
                 from_iso8601_date('2026-12-08') AS dt"
            ),
            None,
        ),
    ];

    let mut started: Vec<(&str, String)> = Vec::new();
    for (case, sql, _) in &cases {
        started.push((case, start(&router, &request(sql)).await));
    }

    for ((case, sql, refusal), (_, id)) in cases.iter().zip(&started) {
        let execution = settled(&router, id).await;
        let state = execution["Status"]["State"].as_str().unwrap_or_default();
        let Some(refusal) = refusal else {
            assert_eq!(
                state, QUERY_STATE_SUCCEEDED,
                "case {case:?}: {sql} must be registered, got {execution:?}"
            );
            continue;
        };
        assert_eq!(
            state, QUERY_STATE_FAILED,
            "case {case:?}: {sql} must be refused, got {execution:?}"
        );
        let reason = execution["Status"]["StateChangeReason"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            reason, refusal,
            "case {case:?}: expected the reason {refusal:?}, got {reason:?}"
        );
    }
}
