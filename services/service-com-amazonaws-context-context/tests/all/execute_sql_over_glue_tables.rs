// SPDX-License-Identifier: CC0-1.0

//! `ExecuteSql` over the AWS Glue tables of a connection: the rows a statement reads are
//! the OBJECTS at each table's location, and every result column is reported under the
//! portable type the Data Catalog records for the column it comes from.
//!
//! The rule, from the operation's own doc — "Runs one read-only SQL query over the tables
//! of a connection in an agent context, and returns the result as typed columns and rows"
//! — with `SqlColumnMetadata$type` ("The column's portable SQL type. It fixes which
//! `SqlValue` member the column's values use") and `SqlValue` ("Exactly one member is set,
//! and the column's `type` determines which member"). So the answer is computed over the
//! data the account's catalog and object store really hold, each column carries the type
//! its catalog column declares, and each value is carried by the member that type fixes.
//!
//! Three crates have to agree for that to hold — AWS Context runs the statement, Glue holds
//! the catalog the tables resolve in, and Amazon S3 holds the data under them — and all
//! three are carried by THIS crate (Glue and Amazon S3 are its own dependencies), so the
//! suite is mounted here rather than in the router and the catalog and the data are built
//! through those services' OWN APIs rather than written into their stores.

use serde_json::{json, Value};

use crate::context_wire::{
    glue_connection_input, mapping, Wire, ACCOUNT, GLUE_CATALOG_ARN, REGION,
};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateConnectionOutput, ExecuteSqlInput,
    ExecuteSqlOutput, SqlColumnMetadata, SqlDataQuery, SqlQuery, SqlTableReference, SqlValue,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, EXECUTE_SQL_INPUT_SCHEMA,
};

/// The bucket the queried data lives in.
const DATA_BUCKET: &str = "context-execute-sql-data";

/// The Data Catalog database the queried tables live in.
const DATABASE: &str = "context_sql_db";

/// The SerDe the tables below are registered with, and the separator its parameters name:
/// a vertical bar, so a value carrying a comma or a quote is still one field.
const LAZY_SIMPLE_SERDE: &str = "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe";
const FIELD_DELIMITER: &str = "|";

/// The XML namespace an Amazon S3 document carries.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The columns of the `orders` table: one per class of `SqlType` a Data Catalog column
/// reads as, as `(column, the Hive type the catalog records)`.
const ORDER_COLUMNS: &[(&str, &str)] = &[
    ("order_id", "int"),
    ("quantity", "bigint"),
    ("unit_price", "decimal(12,2)"),
    ("weight", "double"),
    ("shipped", "boolean"),
    ("label", "string"),
    ("ordered_on", "date"),
    ("dispatched_at", "timestamp"),
    ("payload", "binary"),
    ("tags", "array<string>"),
];

/// The object under the `orders` table's location: a header line the table declares, two
/// rows of data, and one row whose every field carries the text that stands for a NULL.
const ORDERS_OBJECT: &str = "order_id|quantity|unit_price|weight|shipped|label|ordered_on|\
     dispatched_at|payload|tags\n\
     1|7|19.99|2.5|true|alpha|2026-01-02|2026-01-02T03:04:05Z|cafe|[\"a\",\"b\"]\n\
     2|0|0.50|-1.25|false|beta|2026-02-03|2026-02-03T04:05:06Z|f00d|[]\n\
     3|\\N|\\N|\\N|\\N|\\N|\\N|\\N|\\N|\\N\n";

/// The ARN of a table of this account's Data Catalog, which is how a statement references
/// one: `GlueTableArn` is "An AWS Glue table, by its fully qualified AWS Glue table ARN, in
/// your account and the current Region".
fn glue_table_arn(table: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT}:table/{DATABASE}/{table}")
}

/// What one `ExecuteSql` request carries: the statement and the tables it reads.
fn sql_input(agent_context_id: &str, connection_id: &str, statement: &str, tables: &[String]) -> ExecuteSqlInput {
    ExecuteSqlInput {
        agent_context_id: agent_context_id.to_string(),
        connection_id: connection_id.to_string(),
        query: SqlDataQuery::Sql(SqlQuery {
            statement: statement.to_string(),
            tables: tables
                .iter()
                .map(|arn| SqlTableReference::glueTableArn(arn.clone()))
                .collect(),
        }),
    }
}

/// Create `bucket` through Amazon S3's own API.
async fn given_bucket(wire: &Wire, case: &str, bucket: &str) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, answered) = wire
        .s3("PUT", &format!("/{bucket}"), configuration.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the bucket {bucket:?} must be created, got {status} with {:?}",
        String::from_utf8_lossy(&answered)
    );
}

/// Put `body` at `key` in `DATA_BUCKET`.
async fn given_object(wire: &Wire, case: &str, key: &str, body: &str) {
    let (status, answered) = wire
        .s3("PUT", &format!("/{DATA_BUCKET}/{key}"), body.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the write of {key:?} must be accepted, got {status} with {:?}",
        String::from_utf8_lossy(&answered)
    );
}

/// Register one Data Catalog table over the objects under `s3://DATA_BUCKET/<location>`,
/// declaring `columns` as the catalog records them.
async fn given_table(
    wire: &Wire,
    case: &str,
    table: &str,
    location: &str,
    columns: &[(&str, &str)],
) {
    let columns: Vec<Value> = columns
        .iter()
        .map(|(name, data_type)| json!({ "Name": name, "Type": data_type }))
        .collect();
    wire.glue(
        case,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": table,
                "TableType": "EXTERNAL_TABLE",
                "Parameters": { "EXTERNAL": "TRUE", "skip.header.line.count": "1" },
                "StorageDescriptor": {
                    "Location": format!("s3://{DATA_BUCKET}/{location}"),
                    "Columns": columns,
                    "SerdeInfo": {
                        "SerializationLibrary": LAZY_SIMPLE_SERDE,
                        "Parameters": { "field.delim": FIELD_DELIMITER },
                    },
                },
            },
        }),
    )
    .await;
}

/// The whole fixture: the object store, the catalog, and the agent context that maps a
/// `GLUE_DATA_CATALOG` connection to it — returning the ids a query is addressed by.
async fn given_queryable_catalog(case: &str) -> (Wire, String, String) {
    let wire = Wire::with_data_catalog();
    given_bucket(&wire, case, DATA_BUCKET).await;
    given_object(&wire, case, "orders/part-0.csv", ORDERS_OBJECT).await;
    // Two objects under one location, so the rows a query reads are the rows of BOTH.
    given_object(
        &wire,
        case,
        "shipments/part-0.csv",
        "shipment_id|carrier\n10|north\n11|south\n",
    )
    .await;
    given_object(
        &wire,
        case,
        "shipments/part-1.csv",
        "shipment_id|carrier\n12|east\n",
    )
    .await;
    // A marker a writer leaves beside the data is not one of the table's splits.
    given_object(&wire, case, "shipments/_SUCCESS", "").await;
    // The `events` table's location names no trailing separator, and a NEIGHBOUR key begins
    // with the same text: what is under the location is what lies below that key path.
    given_object(
        &wire,
        case,
        "events/part-0.csv",
        "event_id|kind\n20|opened\n21|closed\n",
    )
    .await;
    given_object(
        &wire,
        case,
        "events-archive/part-0.csv",
        "event_id|kind\n90|archived\n91|archived\n92|archived\n",
    )
    .await;
    wire.glue(case, "CreateDatabase", &json!({ "DatabaseInput": { "Name": DATABASE } }))
        .await;
    given_table(&wire, case, "orders", "orders/", ORDER_COLUMNS).await;
    given_table(
        &wire,
        case,
        "shipments",
        "shipments/",
        &[("shipment_id", "int"), ("carrier", "string")],
    )
    .await;
    given_table(
        &wire,
        case,
        "events",
        "events",
        &[("event_id", "int"), ("kind", "string")],
    )
    .await;

    let connection: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            context::ops::types::CREATE_CONNECTION_INPUT_SCHEMA,
            &glue_connection_input("sql-catalog"),
            200,
        )
        .await;
    assert_eq!(
        connection.data_source.location.arn, GLUE_CATALOG_ARN,
        "case {case:?}: the connection must front this account's Data Catalog"
    );
    let agent_context: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some("sql-context".to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    (wire, agent_context.id, connection.id)
}

/// The column metadata one result column must carry: its name, portable type, the engine
/// type name, and the width and zone the type carries.
#[derive(Debug, PartialEq)]
struct ReportedColumn {
    name: String,
    sql_type: String,
    type_name: String,
    nullable: bool,
    precision: Option<i32>,
    scale: Option<i32>,
    time_zone: Option<String>,
}

impl ReportedColumn {
    fn of(metadata: &SqlColumnMetadata) -> Self {
        Self {
            name: metadata.name.clone(),
            sql_type: metadata.r#type.clone(),
            type_name: metadata.type_name.clone(),
            nullable: metadata.nullable,
            precision: metadata.precision,
            scale: metadata.scale,
            time_zone: metadata.time_zone.clone(),
        }
    }

    /// The expected column, written as the table below reads.
    fn expected(
        name: &str,
        sql_type: &str,
        type_name: &str,
        width: Option<(i32, Option<i32>)>,
        time_zone: Option<&str>,
    ) -> Self {
        Self {
            name: name.to_string(),
            sql_type: sql_type.to_string(),
            type_name: type_name.to_string(),
            // A Data Catalog column carries no NOT NULL constraint, so every result column
            // can hold NULL.
            nullable: true,
            precision: width.map(|(precision, _)| precision),
            scale: width.and_then(|(_, scale)| scale),
            time_zone: time_zone.map(str::to_string),
        }
    }
}

/// One value as this suite compares it: the union member it arrived in and what it holds,
/// so a value in the WRONG member can never compare equal to the right one.
fn reported_value(value: &SqlValue) -> String {
    match value {
        SqlValue::nullValue(set) => format!("nullValue({set})"),
        SqlValue::booleanValue(value) => format!("booleanValue({value})"),
        SqlValue::longValue(value) => format!("longValue({value})"),
        SqlValue::doubleValue(value) => format!("doubleValue({value})"),
        SqlValue::stringValue(value) => format!("stringValue({value})"),
        SqlValue::blobValue(value) => format!("blobValue({})", String::from_utf8_lossy(value)),
        SqlValue::jsonValue(value) => format!("jsonValue({value})"),
    }
}

/// The answer's rows as this suite compares them.
fn reported_rows(answered: &ExecuteSqlOutput) -> Vec<Vec<String>> {
    answered
        .rows
        .iter()
        .map(|row| row.values.iter().map(reported_value).collect())
        .collect()
}

/// RULE: every result column is reported under the portable type its Data Catalog column
/// declares, with the engine type name and the width that type carries, and every value
/// arrives in the `SqlValue` member that type fixes — a missing field as `nullValue`.
///
/// The table spans one column per class of catalog type: the integer widths, the two
/// floating-point types, the exact decimal, text, the date and the instant, binary data and
/// a complex type.
#[tokio::test]
async fn a_result_columns_type_is_the_catalog_type_of_the_column_it_reads() {
    let case = "every column of the orders table";
    let (wire, agent_context_id, connection_id) = given_queryable_catalog(case).await;
    let arn = glue_table_arn("orders");
    let projection: Vec<String> = ORDER_COLUMNS
        .iter()
        .map(|(column, _)| format!("\"{column}\""))
        .collect();
    let statement = format!(
        "SELECT {} FROM \"{arn}\" ORDER BY \"order_id\"",
        projection.join(", ")
    );

    let answered: ExecuteSqlOutput = wire
        .served(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                &statement,
                std::slice::from_ref(&arn),
            ),
            200,
        )
        .await;

    let expected_columns = vec![
        ReportedColumn::expected("order_id", "INTEGER", "Int32", None, None),
        ReportedColumn::expected("quantity", "BIGINT", "Int64", None, None),
        ReportedColumn::expected(
            "unit_price",
            "DECIMAL",
            "Decimal(12, 2, 128)",
            Some((12, Some(2))),
            None,
        ),
        ReportedColumn::expected("weight", "DOUBLE", "Float64", None, None),
        ReportedColumn::expected("shipped", "BOOLEAN", "Boolean", None, None),
        ReportedColumn::expected("label", "VARCHAR", "Utf8", None, None),
        ReportedColumn::expected("ordered_on", "DATE", "Date32", None, None),
        ReportedColumn::expected(
            "dispatched_at",
            "TIMESTAMP",
            "Timestamp(MICROSECOND)",
            None,
            None,
        ),
        ReportedColumn::expected("payload", "VARBINARY", "Binary", None, None),
        ReportedColumn::expected("tags", "ARRAY", "List", None, None),
    ];
    let reported: Vec<ReportedColumn> = answered
        .column_metadata
        .iter()
        .map(ReportedColumn::of)
        .collect();
    assert_eq!(
        reported, expected_columns,
        "case {case:?}: expected {expected_columns:?}, got {reported:?}"
    );

    let expected_rows = vec![
        vec![
            "longValue(1)".to_string(),
            "longValue(7)".to_string(),
            "stringValue(19.99)".to_string(),
            "doubleValue(2.5)".to_string(),
            "booleanValue(true)".to_string(),
            "stringValue(alpha)".to_string(),
            "stringValue(2026-01-02)".to_string(),
            "stringValue(2026-01-02T03:04:05Z)".to_string(),
            "blobValue(cafe)".to_string(),
            "jsonValue([\"a\",\"b\"])".to_string(),
        ],
        vec![
            "longValue(2)".to_string(),
            "longValue(0)".to_string(),
            "stringValue(0.50)".to_string(),
            "doubleValue(-1.25)".to_string(),
            "booleanValue(false)".to_string(),
            "stringValue(beta)".to_string(),
            "stringValue(2026-02-03)".to_string(),
            "stringValue(2026-02-03T04:05:06Z)".to_string(),
            "blobValue(f00d)".to_string(),
            "jsonValue([])".to_string(),
        ],
        // The row whose every field carries the SerDe's NULL text: one `nullValue` per
        // column, whatever that column's type.
        (0..ORDER_COLUMNS.len())
            .map(|position| {
                if position == 0 {
                    "longValue(3)".to_string()
                } else {
                    "nullValue(true)".to_string()
                }
            })
            .collect(),
    ];
    let rows = reported_rows(&answered);
    assert_eq!(
        rows, expected_rows,
        "case {case:?}: expected {expected_rows:?}, got {rows:?}"
    );
}

/// RULE: the rows a statement reads are the records the OBJECTS at the table's location
/// hold — every split of it, and nothing a reader of a location skips — and the engine
/// computes over them as the values they are rather than as their text.
#[tokio::test]
async fn the_rows_a_statement_reads_are_the_objects_at_the_tables_location() {
    let case = "both splits of the shipments table";
    let (wire, agent_context_id, connection_id) = given_queryable_catalog(case).await;
    let shipments = glue_table_arn("shipments");
    let orders = glue_table_arn("orders");

    let counted: ExecuteSqlOutput = wire
        .served(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                &format!("SELECT COUNT(*) AS \"rows\" FROM \"{shipments}\""),
                std::slice::from_ref(&shipments),
            ),
            200,
        )
        .await;
    assert_eq!(
        reported_rows(&counted),
        vec![vec!["longValue(3)".to_string()]],
        "case {case:?}: the three records of the table's two splits are its rows, got {:?}",
        reported_rows(&counted)
    );

    // A location naming no trailing separator still means the place below that key path:
    // the neighbour whose key begins with the same text is not one of this table's splits.
    let events = glue_table_arn("events");
    let bounded: ExecuteSqlOutput = wire
        .served(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                &format!("SELECT COUNT(*) AS \"rows\" FROM \"{events}\""),
                std::slice::from_ref(&events),
            ),
            200,
        )
        .await;
    assert_eq!(
        reported_rows(&bounded),
        vec![vec!["longValue(2)".to_string()]],
        "case {case:?}: only the two records under the table's own location, got {:?}",
        reported_rows(&bounded)
    );

    // A comparison over a numeric column computes over NUMBERS: read as text, "7" would not
    // be greater than "3" and "0" would be.
    let filtered: ExecuteSqlOutput = wire
        .served(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                &format!(
                    "SELECT \"label\" FROM \"{orders}\" WHERE \"quantity\" > 3 \
                     ORDER BY \"label\""
                ),
                std::slice::from_ref(&orders),
            ),
            200,
        )
        .await;
    assert_eq!(
        reported_rows(&filtered),
        vec![vec!["stringValue(alpha)".to_string()]],
        "case {case:?}: only the row whose quantity is above three, got {:?}",
        reported_rows(&filtered)
    );

    // A COMPUTED column has no catalog column behind it, so its type is the class of the
    // values the engine answered with.
    let aggregated: ExecuteSqlOutput = wire
        .served(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                &format!(
                    "SELECT SUM(\"quantity\") AS \"total\", AVG(\"weight\") AS \"mean\" \
                     FROM \"{orders}\""
                ),
                &[orders],
            ),
            200,
        )
        .await;
    let computed: Vec<ReportedColumn> = aggregated
        .column_metadata
        .iter()
        .map(ReportedColumn::of)
        .collect();
    let expected_computed = vec![
        ReportedColumn::expected("total", "BIGINT", "Int64", None, None),
        ReportedColumn::expected("mean", "DOUBLE", "Float64", None, None),
    ];
    assert_eq!(
        computed, expected_computed,
        "case {case:?}: expected {expected_computed:?}, got {computed:?}"
    );
    assert_eq!(
        reported_rows(&aggregated),
        vec![vec![
            "longValue(7)".to_string(),
            "doubleValue(0.625)".to_string()
        ]],
        "case {case:?}: the engine's own aggregate over the table's rows, got {:?}",
        reported_rows(&aggregated)
    );
}

/// One refusal row: the request, and the status and error code it must draw.
struct Refusal {
    case: &'static str,
    /// `None` for "the agent context the fixture created".
    agent_context: Option<&'static str>,
    /// `None` for "the connection the agent context maps".
    connection: Option<&'static str>,
    /// The statement, written with the placeholders [`filled`] resolves.
    statement: &'static str,
    /// The tables the request lists, with the same placeholders.
    tables: &'static [&'static str],
    expected_status: u16,
    expected_code: &'static str,
}

/// One row's text with its placeholders resolved: `{table}` is the `orders` table of the
/// fixture, `{absent}` a table of the same database that nothing holds, `{partial}` an ARN
/// that names a database and no table under it, `{foreign_account}` and `{foreign_region}`
/// the same table in another account and in another Region, and `{unmapped}` the agent
/// context that maps another connection than the one the query runs over.
fn filled(text: &str, unmapped_agent_context: &str) -> String {
    text.replace("{table}", &glue_table_arn("orders"))
        .replace("{absent}", &glue_table_arn("absent"))
        .replace(
            "{partial}",
            &format!("arn:aws:glue:{REGION}:{ACCOUNT}:table/{DATABASE}"),
        )
        .replace(
            "{foreign_account}",
            &format!("arn:aws:glue:{REGION}:999999999999:table/{DATABASE}/orders"),
        )
        .replace(
            "{foreign_region}",
            &format!("arn:aws:glue:eu-west-1:{ACCOUNT}:table/{DATABASE}/orders"),
        )
        .replace("{unmapped}", unmapped_agent_context)
}

/// RULE: a query is refused for what it addresses rather than answered with rows nothing
/// holds — a resource this account does not hold is the modelled 404, and a request this
/// service will not run is the modelled 400.
///
/// The rows span each reference a request carries (the agent context, the connection, a
/// table it reads) and each way a statement cannot be run (not a query, two statements,
/// unreadable, a relation the request did not list).
#[tokio::test]
async fn a_query_that_cannot_be_answered_is_refused() {
    let case = "the refusal table";
    let (wire, agent_context_id, connection_id) = given_queryable_catalog(case).await;
    // A second agent context that maps a DIFFERENT connection, so the connection the
    // fixture's query runs over is one it does not map.
    let other: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            context::ops::types::CREATE_CONNECTION_INPUT_SCHEMA,
            &glue_connection_input("other-catalog"),
            200,
        )
        .await;
    let unmapped: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some("maps-another".to_string()),
                connection_mappings: vec![mapping(&other.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    let unmapped_id = unmapped.id;

    let rows: &[Refusal] = &[
        Refusal {
            case: "an agent context this account does not hold",
            agent_context: Some("ac-00000000000000000000000000000000"),
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{table}\"",
            tables: &["{table}"],
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
        },
        Refusal {
            case: "a connection this account does not hold",
            agent_context: None,
            connection: Some("conn-00000000000000000000000000000000"),
            statement: "SELECT \"order_id\" FROM \"{table}\"",
            tables: &["{table}"],
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
        },
        Refusal {
            case: "a connection the addressed agent context does not map",
            agent_context: Some("{unmapped}"),
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{table}\"",
            tables: &["{table}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a table the Data Catalog does not hold",
            agent_context: None,
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{absent}\"",
            tables: &["{absent}"],
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
        },
        Refusal {
            case: "a reference that names no table at all",
            agent_context: None,
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{partial}\"",
            tables: &["{partial}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a table of another account's Data Catalog",
            agent_context: None,
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{foreign_account}\"",
            tables: &["{foreign_account}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a table of another Region",
            agent_context: None,
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{foreign_region}\"",
            tables: &["{foreign_region}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a statement that is not a query",
            agent_context: None,
            connection: None,
            statement: "DELETE FROM \"{table}\"",
            tables: &["{table}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a statement that writes through a common table expression",
            agent_context: None,
            connection: None,
            statement: "WITH c AS (INSERT INTO \"{table}\" (\"order_id\") VALUES (9) \
                        RETURNING \"order_id\") SELECT \"order_id\" FROM c",
            tables: &["{table}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "two statements in one",
            agent_context: None,
            connection: None,
            statement: "SELECT \"order_id\" FROM \"{table}\"; SELECT 1",
            tables: &["{table}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a statement that does not read as SQL",
            agent_context: None,
            connection: None,
            statement: "SELECT FROM WHERE",
            tables: &["{table}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
        Refusal {
            case: "a relation the request did not list",
            agent_context: None,
            connection: None,
            statement: "SELECT \"order_id\" FROM \"unlisted\"",
            tables: &["{table}"],
            expected_status: 400,
            expected_code: "ValidationException",
        },
    ];

    for row in rows {
        let tables: Vec<String> = row
            .tables
            .iter()
            .map(|table| filled(table, &unmapped_id))
            .collect();
        let addressed_context = row
            .agent_context
            .map_or_else(|| agent_context_id.clone(), |named| filled(named, &unmapped_id));
        let addressed_connection = row.connection.unwrap_or(&connection_id);
        let (status, code, message) = wire
            .refused(
                row.case,
                "ExecuteSql",
                EXECUTE_SQL_INPUT_SCHEMA,
                &sql_input(
                    &addressed_context,
                    addressed_connection,
                    &filled(row.statement, &unmapped_id),
                    &tables,
                ),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (row.expected_status, row.expected_code),
            "case {:?}: expected {} {}, got {status} {code} with {message:?}",
            row.case,
            row.expected_status,
            row.expected_code
        );
        assert!(
            !message.is_empty(),
            "case {:?}: a refusal states why, got an empty message",
            row.case
        );
    }
}

/// RULE: the width a catalog type names is reported only within the width that type can
/// really have — DECIMAL carries 1 to 38 digits of precision and a scale no wider than its
/// precision, and a fractional-second precision is at most nanoseconds — so no width written
/// into a table definition decides how much a value's exact form lays out.
///
/// The rows span a width inside the range, each published bound, and a width far past it.
#[tokio::test]
async fn a_catalog_types_width_is_held_to_the_width_that_type_can_have() {
    let case = "a catalog type naming an impossible width";
    let (wire, agent_context_id, connection_id) = given_queryable_catalog(case).await;
    given_object(
        &wire,
        case,
        "widths/part-0.csv",
        "narrow|widest|absurd|stamped\n1.5|2.5|3.5|2026-01-02T03:04:05Z\n",
    )
    .await;
    given_table(
        &wire,
        case,
        "widths",
        "widths/",
        &[
            ("narrow", "decimal(5,2)"),
            ("widest", "decimal(38,38)"),
            ("absurd", "decimal(10,2147483647)"),
            ("stamped", "timestamp(99)"),
        ],
    )
    .await;
    let arn = glue_table_arn("widths");

    let answered: ExecuteSqlOutput = wire
        .served(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                &format!(
                    "SELECT \"narrow\", \"widest\", \"absurd\", \"stamped\" FROM \"{arn}\""
                ),
                std::slice::from_ref(&arn),
            ),
            200,
        )
        .await;

    let reported: Vec<ReportedColumn> = answered
        .column_metadata
        .iter()
        .map(ReportedColumn::of)
        .collect();
    let expected = vec![
        ReportedColumn::expected("narrow", "DECIMAL", "Decimal(5, 2, 128)", Some((5, Some(2))), None),
        ReportedColumn::expected(
            "widest",
            "DECIMAL",
            "Decimal(38, 38, 128)",
            Some((38, Some(38))),
            None,
        ),
        // A scale no decimal has is held at that decimal's own precision, and a
        // fractional-second precision at the finest one an instant is written to.
        ReportedColumn::expected(
            "absurd",
            "DECIMAL",
            "Decimal(10, 10, 128)",
            Some((10, Some(10))),
            None,
        ),
        ReportedColumn::expected(
            "stamped",
            "TIMESTAMP",
            "Timestamp(MICROSECOND)",
            Some((9, None)),
            None,
        ),
    ];
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {expected:?}, got {reported:?}"
    );

    let rows = reported_rows(&answered);
    let expected_rows = vec![vec![
        "stringValue(1.50)".to_string(),
        format!("stringValue(2.{})", "5".to_string() + &"0".repeat(37)),
        format!("stringValue(3.{})", "5".to_string() + &"0".repeat(9)),
        "stringValue(2026-01-02T03:04:05Z)".to_string(),
    ]];
    assert_eq!(
        rows, expected_rows,
        "case {case:?}: expected {expected_rows:?}, got {rows:?}"
    );
}

/// RULE: what a statement may ANSWER with is bounded by the engine it runs on, so a
/// statement whose answer never ends is refused with the engine's own sentence rather than
/// grown in this process until it cannot answer at all.
#[tokio::test]
async fn a_statement_whose_answer_never_ends_is_refused() {
    let case = "an unbounded recursive query";
    let (wire, agent_context_id, connection_id) = given_queryable_catalog(case).await;
    let arn = glue_table_arn("orders");
    let (status, code, message) = wire
        .refused(
            case,
            "ExecuteSql",
            EXECUTE_SQL_INPUT_SCHEMA,
            &sql_input(
                &agent_context_id,
                &connection_id,
                "WITH RECURSIVE n(\"i\") AS (SELECT 1 UNION ALL SELECT \"i\" + 1 FROM n) \
                 SELECT \"i\" FROM n",
                std::slice::from_ref(&arn),
            ),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} {code} with {message:?}"
    );
    assert!(
        message.contains("larger than this endpoint serves"),
        "case {case:?}: the refusal must be the engine's own answer ceiling, got {message:?}"
    );
}
