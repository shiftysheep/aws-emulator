// SPDX-License-Identifier: CC0-1.0

//! What `ColumnInfo$Precision` reports for a CHARACTER column of a query's result set.
//!
//! THE RULE UNDER TEST: a result column's precision is derived from the column's resolved TYPE,
//! and the character type carries the LENGTH that type names — Athena's SQL, which is Trino's,
//! types `'abc'` as `varchar(3)`, and a cast names whatever length it writes — so a column of
//! such a type reports that length, while the UNBOUNDED character type reports the maximum
//! length it holds. `ColumnInfo$Precision` is documented "for DECIMAL data types, specifies the
//! total number of digits, up to 38" (`smithy_query(query="shape",shape="ColumnInfo")`), and a
//! JDBC/ODBC client sizes a column, allocates its buffer and formats its values from it.
//!
//! The same number is reported in BOTH places a read of a result set carries the column
//! metadata: the modelled `ResultSet.ResultSetMetadata.ColumnInfo` and the flattened
//! `ResultSet.ColumnInfos` beside it.
//!
//! The rows differ along what gives the column its type: the length of a projected literal, a
//! cast that names a length, a cast to the unbounded type, an expression over a stored column
//! declared without a length, and the types that are no character type at all.
//!
//! Driven over the wire through the same router the emulator boots.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::QUERY_STATE_SUCCEEDED;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, router, settled, start};

/// Where the queries of this suite write their results.
const OUTPUT_LOCATION: &str = "s3://athena-results/column-precision/";

/// The database the statements of this suite run in, so they see each other's writes and no
/// other suite's.
const DATABASE: &str = "column_precision";

/// The maximum length the UNBOUNDED character type holds, which is the precision a column of
/// that type reports — the largest value a 32-bit `ColumnInfo$Precision` carries.
const UNBOUNDED_VARCHAR_LENGTH: i64 = 2_147_483_647;

/// A `StartQueryExecution` body for `sql`.
fn query(sql: &str) -> Value {
    json!({
        "QueryString": sql,
        "QueryExecutionContext": { "Database": DATABASE },
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
    })
}

/// Run `sql` to completion and fail the suite if it did not succeed.
async fn ran(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
    let id = start(router, &query(sql)).await;
    let execution = settled(router, &id).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: the statement {sql:?} must succeed, got {execution:?}"
    );
    id
}

/// The whole result set of `id`, as the one page it fits in.
async fn results(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 1000 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body:?}"
    );
    body
}

/// One row of the table: a statement, the type its one column reports and the precision that
/// type carries.
struct PrecisionCase {
    /// What the row is about.
    case: &'static str,
    /// The statement submitted.
    sql: &'static str,
    /// The `ColumnInfo$Type` its one column must report.
    column_type: &'static str,
    /// The `ColumnInfo$Precision` that type carries.
    precision: i64,
}

/// The rows, spanning what fixes a character column's length — and the types that carry no
/// length at all, so the rule cannot have been applied to everything.
fn precision_cases() -> Vec<PrecisionCase> {
    vec![
        PrecisionCase {
            case: "a literal of three characters",
            sql: "SELECT 'abc' AS label",
            column_type: "varchar",
            precision: 3,
        },
        PrecisionCase {
            case: "a literal of thirteen characters",
            sql: "SELECT 'Hello, World!' AS greeting",
            column_type: "varchar",
            precision: 13,
        },
        PrecisionCase {
            // The length is counted in CHARACTERS, as a character type's length is, so a
            // literal of characters outside ASCII is as long as it reads.
            case: "a literal of characters outside ASCII",
            sql: "SELECT 'clé☕' AS label",
            column_type: "varchar",
            precision: 4,
        },
        PrecisionCase {
            case: "a literal of no characters at all",
            sql: "SELECT '' AS empty",
            column_type: "varchar",
            precision: 0,
        },
        PrecisionCase {
            case: "a cast naming a length of its own",
            sql: "SELECT CAST('abc' AS varchar(20)) AS padded",
            column_type: "varchar",
            precision: 20,
        },
        PrecisionCase {
            case: "a cast to the fixed-width character type",
            sql: "SELECT CAST('abc' AS char(7)) AS fixed",
            column_type: "varchar",
            precision: 7,
        },
        PrecisionCase {
            case: "a cast to the unbounded character type",
            sql: "SELECT CAST(1 AS varchar) AS unbounded",
            column_type: "varchar",
            precision: UNBOUNDED_VARCHAR_LENGTH,
        },
        PrecisionCase {
            // A reading whose signature answers the unbounded type keeps that type's maximum
            // length, whatever it was applied to.
            case: "a reading whose signature answers the unbounded type",
            sql: "SELECT lower('ABC') AS folded",
            column_type: "varchar",
            precision: UNBOUNDED_VARCHAR_LENGTH,
        },
        PrecisionCase {
            case: "a column declared without a length, read from stored rows",
            sql: "SELECT label FROM widths ORDER BY id",
            column_type: "varchar",
            precision: UNBOUNDED_VARCHAR_LENGTH,
        },
        PrecisionCase {
            case: "a 32-bit integer, whose precision is its own width",
            sql: "SELECT 1 AS n",
            column_type: "integer",
            precision: 10,
        },
        PrecisionCase {
            case: "a 64-bit integer",
            sql: "SELECT count(*) AS n FROM widths",
            column_type: "bigint",
            precision: 19,
        },
        PrecisionCase {
            case: "a boolean, which is no number at all",
            sql: "SELECT true AS flag",
            column_type: "boolean",
            precision: 0,
        },
        PrecisionCase {
            case: "an exact decimal, whose precision its declaration names",
            sql: "SELECT CAST('1.25' AS decimal(9, 2)) AS amount",
            column_type: "decimal",
            precision: 9,
        },
    ]
}

/// RULE: the precision a result column reports is the one its resolved TYPE carries, and the
/// same value is reported in both places the read carries the column metadata.
#[tokio::test]
async fn a_character_column_reports_the_length_of_its_own_type() {
    let router = router();
    // One stored table, so a column DECLARED without a length is a row of the table above.
    ran(
        &router,
        "setup",
        "CREATE TABLE widths (id integer, label varchar)",
    )
    .await;
    ran(
        &router,
        "setup",
        "INSERT INTO widths VALUES (1, 'desk'), (2, 'lamp')",
    )
    .await;

    let cases = precision_cases();
    let mut started: Vec<(&PrecisionCase, String)> = Vec::new();
    for case in &cases {
        started.push((case, ran(&router, case.case, case.sql).await));
    }

    for (case, id) in &started {
        let name = case.case;
        let body = results(&router, name, id).await;
        let result_set = &body["ResultSet"];
        let modelled = result_set["ResultSetMetadata"]["ColumnInfo"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {name:?}: the column metadata must be a present list, got {body:?}")
            });
        let column = modelled
            .first()
            .unwrap_or_else(|| panic!("case {name:?}: expected one column, got {body:?}"));
        assert_eq!(
            column["Type"].as_str(),
            Some(case.column_type),
            "case {name:?}: expected Type {:?}, got {column:?}",
            case.column_type
        );
        assert_eq!(
            column["Precision"].as_i64(),
            Some(case.precision),
            "case {name:?}: expected Precision {}, got {column:?}",
            case.precision
        );

        // The flattened view carries the SAME column metadata, precision included: a client
        // reading either place sizes the column the same way.
        let flattened = result_set["ColumnInfos"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {name:?}: the flattened columns must be present, got {body:?}")
            });
        assert_eq!(
            flattened, modelled,
            "case {name:?}: the flattened columns must be the modelled ones, got {result_set:?}"
        );
    }
}

/// RULE: the length a character column reports is a property of its TYPE and not of the values
/// the run produced — the same projection over a relation with no rows at all reports the same
/// precision as one over rows of a different length.
#[tokio::test]
async fn the_length_is_the_types_and_not_the_values() {
    let router = router();
    ran(
        &router,
        "setup",
        "CREATE TABLE sized (id integer, label varchar)",
    )
    .await;
    ran(
        &router,
        "setup",
        "INSERT INTO sized VALUES (1, 'a much longer value than the literal')",
    )
    .await;

    // (case, the statement) — the same literal projected beside rows of another length, over
    // no rows at all, and over several rows.
    let rows: Vec<(&str, String)> = vec![
        (
            "beside a stored value of another length",
            "SELECT 'abcde' AS label FROM sized".to_string(),
        ),
        (
            "over no rows at all",
            "SELECT 'abcde' AS label FROM sized WHERE 1 = 0".to_string(),
        ),
        (
            "over several rows",
            "SELECT 'abcde' AS label FROM (VALUES (1), (2), (3)) AS t(n)".to_string(),
        ),
    ];

    for (case, sql) in &rows {
        let id = ran(&router, case, sql).await;
        let body = results(&router, case, &id).await;
        let column = body["ResultSet"]["ResultSetMetadata"]["ColumnInfo"][0].clone();
        assert_eq!(
            column["Precision"].as_i64(),
            Some(5),
            "case {case:?}: expected the literal's own length, got {column:?}"
        );
    }
}
