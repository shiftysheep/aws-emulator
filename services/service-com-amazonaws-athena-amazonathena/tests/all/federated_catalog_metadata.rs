// SPDX-License-Identifier: CC0-1.0

//! The metadata of a data catalog whose own CONNECTOR FUNCTION serves it: `GetTableMetadata`,
//! `ListTableMetadata`, `GetDatabase` and `ListDatabases` over a `LAMBDA` catalog, against the
//! real function the catalog's parameters name.
//!
//! **The rule under test.** `DataCatalog$Parameters` documents the `LAMBDA` type as naming the
//! Lambda function the catalog is served by — one function per role (`metadata-function` with
//! `record-function`) or one composite `function` — so Athena holds no copy of such a
//! catalog's metadata: every metadata read INVOKES the registered metadata function and reports
//! what that function described. The function is handed one request document per step (a
//! `PingRequest` first, then the `ListSchemasRequest`, `ListTablesRequest` or `GetTableRequest`
//! the read needs), and a table's columns are the fields of the Arrow schema its
//! `GetTableResponse` carries, each reported with its name and the Athena type name of its Arrow
//! type. A step the connector RAISES on — a table it does not describe among them — is reported
//! as that exception, so the client reads its own connector's failure rather than a blanket
//! refusal of the catalog.
//!
//! The rows differ along what the rule generalises over: the Arrow type of each column
//! (integer widths, text, boolean, exact decimal, instant, date, a nested record), which
//! columns the response names as partition columns, how many tables and databases the
//! connector lists, and the two ways a read can fail to reach a connector at all (a function
//! that raises for the table asked about, and a catalog naming a function AWS Lambda does not
//! hold).
//!
//! Both services are mounted on the ONE shared engine the router mounts them on, so the
//! function the catalog names IS the function a client created in this emulator's AWS Lambda:
//! the Athena calls go in as the `restJson1` requests a client sends, the function is created
//! with the `CreateFunction` request a client sends, and the connector's answers are produced by
//! that function's own Python handler rather than by anything this suite stands in for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, error_code, message, ACCOUNT_ACCESS_KEY_ID, SIGNING_REGION};

/// Where `CreateFunction` and `GetFunctionConfiguration` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The `State` a function reports once it can be invoked (`FunctionConfiguration$State`:
/// "Active" once "the function is ready to be invoked").
const FUNCTION_ACTIVE: &str = "Active";

/// The runtime the connector's handler is written for, the module its package carries it in,
/// and the handler that module exports.
const RUNTIME: &str = "python3.12";
const MODULE: &str = "index.py";
const HANDLER: &str = "index.handler";

/// An execution role ARN inside Lambda's own `Role` pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/connector-exec";

/// How long one poll of a state the clock owes waits before reading again, and the ceiling on
/// how long a wait for the connector function to become invocable is given: generously wider
/// than the span this emulator holds a created function before it, so a loaded host decides
/// nothing here.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const PATIENCE: Duration = Duration::from_secs(60);

/// The database the connector serves, and the one it serves beside it.
const INVENTORY: &str = "inventory";
const ARCHIVE: &str = "archive";

/// The exception class the connector's handler raises for a request it cannot answer, which is
/// what the run itself fails with — and which stays INSIDE the run: the relayed failure names
/// the invoker's own class instead ([`LAMBDA_FUNCTION_EXCEPTION`]).
const RAISED_TYPE: &str = "TableNotFound";

/// The fixed text a refused metadata read states the exception its connector invocation ended
/// in after, and the classes the two ways such a hop can end are stated as: the invoker's
/// exception for a run that RAISED, and the Lambda client's own exception for an invocation AWS
/// Lambda refused because it holds no such function.
const RELAY_PREFIX: &str = "Failed to invoke lambda function due to ";
const LAMBDA_FUNCTION_EXCEPTION: &str =
    "com.amazonaws.services.lambda.invoke.LambdaFunctionException";
const RESOURCE_NOT_FOUND_EXCEPTION: &str =
    "com.amazonaws.services.lambda.model.ResourceNotFoundException";

/// Athena and AWS Lambda on ONE shared engine, the way the router mounts every service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// One request addressed to AWS Lambda's own `restJson1` wire.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://lambda.{SIGNING_REGION}.amazonaws.com{path}"))
        .header("host", format!("lambda.{SIGNING_REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={ACCOUNT_ACCESS_KEY_ID}/20260101/{SIGNING_REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(
            if body.is_null() { Vec::new() } else { body.to_string().into_bytes() },
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One field of a table the connector describes: the column name and its Arrow type.
fn field(name: &str, data_type: arrow_schema::DataType) -> arrow_schema::Field {
    arrow_schema::Field::new(name, data_type, true)
}

/// The Arrow schema of `fields` as a connector carries it in a `GetTableResponse`: base64 of
/// the Arrow IPC schema message, written by the same Apache implementation of that format the
/// emulator reads it with.
fn encoded_schema(fields: Vec<arrow_schema::Field>) -> String {
    let schema = arrow_schema::Schema::new(fields);
    let mut bytes: Vec<u8> = Vec::new();
    let writer = arrow_ipc::writer::StreamWriter::try_new(&mut bytes, &schema)
        .expect("the schema is written");
    writer.into_inner().expect("the stream finishes");
    aws_smithy_types::base64::encode(&bytes)
}

/// One column a connector describes: its Arrow field, and the Athena type name the read of
/// its table has to report that field's type under.
type DescribedColumn = (arrow_schema::Field, &'static str);

/// The columns of the `parts` table, as Arrow fields — one per Arrow type this suite's rule
/// spans — with the Athena type name each one has to be reported under.
fn parts_columns() -> Vec<DescribedColumn> {
    use arrow_schema::{DataType, Fields, TimeUnit};
    vec![
        (field("part_id", DataType::Int64), "bigint"),
        (field("title", DataType::Utf8), "varchar"),
        (field("quantity", DataType::Int32), "int"),
        (field("shelf", DataType::Int16), "smallint"),
        (field("in_stock", DataType::Boolean), "boolean"),
        (field("price", DataType::Decimal128(10, 2)), "decimal(10,2)"),
        (field("weight", DataType::Float64), "double"),
        (field("rate", DataType::Float32), "real"),
        (field("sku", DataType::Binary), "varbinary"),
        (field("released", DataType::Date32), "date"),
        (
            field("updated", DataType::Timestamp(TimeUnit::Microsecond, None)),
            "timestamp",
        ),
        (
            field(
                "origin",
                DataType::Struct(Fields::from(vec![
                    field("city", DataType::Utf8),
                    field("zip", DataType::Int32),
                ])),
            ),
            "struct<city:varchar,zip:int>",
        ),
    ]
}

/// The columns of the `orders` table: a second table whose shape is nothing like the first's.
fn orders_columns() -> Vec<DescribedColumn> {
    use arrow_schema::{DataType, TimeUnit};
    vec![
        (field("order_id", DataType::Int64), "bigint"),
        (
            field("placed", DataType::Timestamp(TimeUnit::Millisecond, None)),
            "timestamp",
        ),
        (field("region", DataType::Utf8), "varchar"),
    ]
}

/// The connector's own handler: one deployment package that answers every metadata request the
/// reads under test make, out of the schemas this suite built.
///
/// It answers a `PingRequest` with the capability report a connector answers one with, lists the
/// schemas and tables it serves, and describes a table by the Arrow schema of its columns —
/// raising [`RAISED_TYPE`] for any table it does not describe, which is what a connector does
/// with a table that is not there.
fn handler_source() -> String {
    let parts: Vec<arrow_schema::Field> =
        parts_columns().into_iter().map(|(field, _)| field).collect();
    let orders: Vec<arrow_schema::Field> = orders_columns()
        .into_iter()
        .map(|(field, _)| field)
        .collect();
    format!(
        r#"
class TableNotFound(Exception):
    pass


SCHEMAS = {{
    "{INVENTORY}": ["parts", "orders"],
    "{ARCHIVE}": [],
}}

TABLES = {{
    "parts": "{parts_schema}",
    "orders": "{orders_schema}",
}}

PARTITIONS = {{
    "parts": ["region_code"],
    "orders": [],
}}


def handler(event, context):
    kind = event.get("@type")
    catalog = event.get("catalogName")
    if kind == "PingRequest":
        return {{
            "@type": "PingResponse",
            "catalogName": catalog,
            "queryId": event.get("queryId"),
            "sourceType": "parts_inventory",
            "capabilities": 23,
            "serDeVersion": 4,
        }}
    if kind == "ListSchemasRequest":
        return {{
            "@type": "ListSchemasResponse",
            "catalogName": catalog,
            "schemas": sorted(SCHEMAS.keys()),
        }}
    if kind == "ListTablesRequest":
        schema = event.get("schemaName")
        if schema not in SCHEMAS:
            raise TableNotFound("Schema not found: " + str(schema))
        return {{
            "@type": "ListTablesResponse",
            "catalogName": catalog,
            "tables": [
                {{"schemaName": schema, "tableName": table}} for table in SCHEMAS[schema]
            ],
            "nextToken": None,
        }}
    if kind == "GetTableRequest":
        named = event.get("tableName") or {{}}
        table = named.get("tableName")
        if table not in TABLES:
            raise TableNotFound("Table not found: " + str(table))
        return {{
            "@type": "GetTableResponse",
            "catalogName": catalog,
            "tableName": named,
            "schema": {{"schema": TABLES[table]}},
            "partitionColumns": PARTITIONS[table],
        }}
    raise TableNotFound("Unsupported request type: " + str(kind))
"#,
        parts_schema = encoded_schema(with_partition_column(parts)),
        orders_schema = encoded_schema(orders),
    )
}

/// The `parts` table's fields with its PARTITION column beside them: the connector carries a
/// partition column as a field of the schema and names it under `partitionColumns`, which is
/// how a read tells the two sets apart.
fn with_partition_column(mut fields: Vec<arrow_schema::Field>) -> Vec<arrow_schema::Field> {
    fields.push(field("region_code", arrow_schema::DataType::Utf8));
    fields
}

/// The deployment package the handler travels in, base64 as `FunctionCode$ZipFile` carries it.
fn package(source: &str) -> String {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options: zip::write::SimpleFileOptions =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    archive.start_file(MODULE, options).expect("the entry starts");
    std::io::Write::write_all(&mut archive, source.as_bytes()).expect("the entry is written");
    let bytes = archive.finish().expect("the archive finishes").into_inner();
    aws_smithy_types::base64::encode(&bytes)
}

/// Create the connector function and wait until AWS Lambda reports it invocable; answers the
/// ARN Lambda minted for it.
async fn given_connector(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Code": { "ZipFile": package(&handler_source()) },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateFunction must answer 201, got {status} with {created}"
    );
    let arn = created["FunctionArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let began = Instant::now();
    loop {
        let (status, configuration) = lambda(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "GetFunctionConfiguration must resolve the created function, got {status} with \
             {configuration}"
        );
        if configuration["State"].as_str() == Some(FUNCTION_ACTIVE) {
            return arn;
        }
        assert!(
            began.elapsed() < PATIENCE,
            "the function must reach {FUNCTION_ACTIVE} within {PATIENCE:?}, last saw \
             {configuration}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Register a `LAMBDA` data catalog served by `function`, in the form `parameters` states it.
async fn given_catalog(router: &MultiServiceRouter, name: &str, parameters: Value) {
    let (status, created) = call(
        router,
        "CreateDataCatalog",
        &json!({ "Name": name, "Type": "LAMBDA", "Parameters": parameters }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateDataCatalog must answer 200, got {status} with {created}"
    );
}

/// The `(Name, Type)` pairs a reported metadata list carries, under `member`.
fn reported_columns(table: &Value, member: &str) -> Vec<(String, String)> {
    table[member]
        .as_array()
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    (
                        column["Name"].as_str().unwrap_or_default().to_string(),
                        column["Type"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One row of [`a_table_is_the_one_the_registered_connector_describes`]: what a failing
/// assertion calls it, the table asked about, the columns the connector describes for it, and
/// the columns its answer names as partition columns.
type TableRow = (
    &'static str,
    &'static str,
    Vec<DescribedColumn>,
    Vec<&'static str>,
);

/// RULE: a table of a connector-served catalog is reported as the connector describes it —
/// every field of the Arrow schema a column carrying its name and the Athena type name of its
/// Arrow type, and the fields the response names as partition columns reported as partition
/// keys instead.
#[tokio::test]
async fn a_table_is_the_one_the_registered_connector_describes() {
    let router = emulator();
    let function = given_connector(&router, "parts-connector").await;
    // The two parameter forms the LAMBDA type documents, each registered as its own catalog:
    // the composite function serving both roles, and a function per role.
    let catalogs = [
        (
            "a catalog registered with one composite function",
            "composite_connector",
            json!({ "function": function }),
        ),
        (
            "a catalog registered with a function per role",
            "split_connector",
            json!({ "metadata-function": function, "record-function": function }),
        ),
    ];
    for (case, name, parameters) in &catalogs {
        given_catalog(&router, name, parameters.clone()).await;
        // The rows differ along the table asked about: the wide one, whose columns span the
        // Arrow types this rule generalises over and which has a partition column, and the
        // narrow one, which has neither.
        let rows: [TableRow; 2] = [
            (
                "the table whose columns span every described type",
                "parts",
                parts_columns(),
                vec!["region_code"],
            ),
            ("a table of three columns", "orders", orders_columns(), vec![]),
        ];
        for (row, table, columns, partitions) in rows {
            let (status, answered) = call(
                &router,
                "GetTableMetadata",
                &json!({
                    "CatalogName": name,
                    "DatabaseName": INVENTORY,
                    "TableName": table,
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}/{row:?}: GetTableMetadata must be served, got {status} with \
                 {answered}"
            );
            let reported = &answered["TableMetadata"];
            assert_eq!(
                reported["Name"].as_str(),
                Some(table),
                "case {case:?}/{row:?}: expected the table {table:?}, got {reported}"
            );
            let expected: Vec<(String, String)> = columns
                .iter()
                .map(|(field, athena_type)| {
                    (field.name().clone(), (*athena_type).to_string())
                })
                .collect();
            let actual = reported_columns(reported, "Columns");
            assert_eq!(
                actual, expected,
                "case {case:?}/{row:?}: expected the described columns {expected:?}, got \
                 {actual:?}"
            );
            let expected_keys: Vec<(String, String)> = partitions
                .iter()
                .map(|name| ((*name).to_string(), "varchar".to_string()))
                .collect();
            let actual_keys = reported_columns(reported, "PartitionKeys");
            assert_eq!(
                actual_keys, expected_keys,
                "case {case:?}/{row:?}: expected the partition keys {expected_keys:?}, got \
                 {actual_keys:?}"
            );
        }
    }
}

/// RULE: the databases and tables of a connector-served catalog are the ones the connector
/// lists, and each listed table is reported with the metadata the connector describes for it.
#[tokio::test]
async fn the_databases_and_tables_are_the_ones_the_connector_lists() {
    let router = emulator();
    let function = given_connector(&router, "listing-connector").await;
    given_catalog(
        &router,
        "listing_catalog",
        json!({ "function": function }),
    )
    .await;

    let (status, listed) = call(
        &router,
        "ListDatabases",
        &json!({ "CatalogName": "listing_catalog" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListDatabases must be served, got {status} with {listed}"
    );
    let names: Vec<String> = listed["DatabaseList"]
        .as_array()
        .map(|databases| {
            databases
                .iter()
                .map(|database| database["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec![ARCHIVE.to_string(), INVENTORY.to_string()],
        "the listing must report the schemas the connector lists, got {names:?}"
    );

    // Each database the connector lists is one a single read resolves, and one it does not
    // list is a database the catalog does not hold.
    for (case, database, expected) in [
        ("a database the connector lists", INVENTORY, true),
        ("the other database it lists", ARCHIVE, true),
        ("a database it does not list", "nowhere", false),
    ] {
        let (status, answered) = call(
            &router,
            "GetDatabase",
            &json!({ "CatalogName": "listing_catalog", "DatabaseName": database }),
        )
        .await;
        if expected {
            assert_eq!(
                status, 200,
                "case {case:?}: GetDatabase must be served, got {status} with {answered}"
            );
            assert_eq!(
                answered["Database"]["Name"].as_str(),
                Some(database),
                "case {case:?}: expected the database {database:?}, got {answered}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: GetDatabase must be refused, got {status} with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "MetadataException",
                "case {case:?}: expected MetadataException, got {answered}"
            );
        }
    }

    // The listing of ONE database's tables reports each table the connector lists, with the
    // metadata it describes for it — the same metadata the single-table read answers with.
    let (status, page) = call(
        &router,
        "ListTableMetadata",
        &json!({ "CatalogName": "listing_catalog", "DatabaseName": INVENTORY }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTableMetadata must be served, got {status} with {page}"
    );
    let listed: Vec<String> = page["TableMetadataList"]
        .as_array()
        .map(|tables| {
            tables
                .iter()
                .map(|table| table["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        vec!["orders".to_string(), "parts".to_string()],
        "the listing must report the tables the connector lists, got {listed:?}"
    );
    let orders = page["TableMetadataList"][0].clone();
    let expected: Vec<(String, String)> = orders_columns()
        .iter()
        .map(|(field, athena_type)| (field.name().clone(), (*athena_type).to_string()))
        .collect();
    let actual = reported_columns(&orders, "Columns");
    assert_eq!(
        actual, expected,
        "the listed table must carry the columns the connector describes, expected \
         {expected:?}, got {actual:?}"
    );

    // A database the connector does not list is one its own answer refuses the listing of.
    let (status, refused) = call(
        &router,
        "ListTableMetadata",
        &json!({ "CatalogName": "listing_catalog", "DatabaseName": "nowhere" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a listing of a schema the connector does not serve must be refused, got {status} with \
         {refused}"
    );
    assert!(
        message(&refused).contains("Schema not found: nowhere"),
        "the refusal must carry the connector's own message, got {:?}",
        message(&refused)
    );
}

/// RULE: a connector-served listing is narrowed by the request's own `Expression` and paged by
/// its own `MaxResults` and `NextToken`, over the tables the connector listed.
#[tokio::test]
async fn a_connector_listing_is_filtered_and_paged_by_the_request() {
    let router = emulator();
    let function = given_connector(&router, "paging-connector").await;
    given_catalog(&router, "paging_catalog", json!({ "function": function })).await;

    // The rows differ along what narrows the listing: nothing, each of the two tables selected
    // by a pattern, a pattern selecting both, and a pattern selecting neither.
    let rows: [(&str, Value, Vec<&str>); 5] = [
        ("no expression at all", Value::Null, vec!["orders", "parts"]),
        ("a pattern naming one table", json!("parts"), vec!["parts"]),
        ("a pattern naming the other", json!("ord*"), vec!["orders"]),
        ("a pattern naming both", json!("*s"), vec!["orders", "parts"]),
        ("a pattern naming neither", json!("ghosts*"), vec![]),
    ];
    for (case, expression, expected) in rows {
        let mut request = json!({ "CatalogName": "paging_catalog", "DatabaseName": INVENTORY });
        if !expression.is_null() {
            request["Expression"] = expression;
        }
        let (status, page) = call(&router, "ListTableMetadata", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTableMetadata must be served, got {status} with {page}"
        );
        let reported = listed_names(&page);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }

    // One table per page: the token resumes at the first name after the page, and the last page
    // carries none.
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _page in 0..4 {
        let mut request = json!({
            "CatalogName": "paging_catalog",
            "DatabaseName": INVENTORY,
            "MaxResults": 1,
        });
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let (status, page) = call(&router, "ListTableMetadata", &request).await;
        assert_eq!(
            status, 200,
            "a page of one must be served, got {status} with {page}"
        );
        let names = listed_names(&page);
        assert!(
            names.len() <= 1,
            "a page of one must report at most one table, got {names:?}"
        );
        seen.extend(names.into_iter().map(str::to_string));
        token = page["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen,
        vec!["orders".to_string(), "parts".to_string()],
        "paging one table at a time must report each table once, got {seen:?}"
    );
    assert!(
        token.is_none(),
        "the last page must carry no token, got {token:?}"
    );
}

/// The table names one `ListTableMetadata` page reports, in the order it reported them.
fn listed_names(page: &Value) -> Vec<&str> {
    page["TableMetadataList"]
        .as_array()
        .map(|tables| {
            tables
                .iter()
                .map(|table| table["Name"].as_str().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a metadata read of a connector-served catalog whose invocation of that connector ended
/// in an exception reports THAT EXCEPTION and nothing else — the fixed relay text, the
/// exception's fully qualified class and its own message — never a sentence about the function
/// the invocation was made to, and never a refusal of the catalog itself.
#[tokio::test]
async fn a_step_the_connector_cannot_answer_is_refused_with_the_exception_it_ended_in() {
    let router = emulator();
    let function = given_connector(&router, "raising-connector").await;
    given_catalog(&router, "raising_catalog", json!({ "function": function.clone() })).await;
    // A catalog naming a function AWS Lambda does not hold is the other way a read reaches no
    // connector, and it is reported the same way: as the exception the invocation ended in —
    // here AWS Lambda's own refusal of it rather than a run that raised.
    let absent = format!("arn:aws:lambda:{SIGNING_REGION}:000000000000:function:no-such-connector");
    given_catalog(&router, "absent_catalog", json!({ "function": absent.clone() })).await;

    // The rows differ along the read made, the step of it the connector could not answer, and
    // the exception the hop ended in: a run that raised — for a table and for a database the
    // connector does not hold — and an invocation AWS Lambda refused.
    let rows: [(&str, &str, Value, String); 4] = [
        (
            "a table the connector does not describe",
            "GetTableMetadata",
            json!({
                "CatalogName": "raising_catalog",
                "DatabaseName": INVENTORY,
                "TableName": "ghosts",
            }),
            format!("{RELAY_PREFIX}{LAMBDA_FUNCTION_EXCEPTION}: Table not found: ghosts"),
        ),
        (
            "a table whose name differs by one character",
            "GetTableMetadata",
            json!({
                "CatalogName": "raising_catalog",
                "DatabaseName": INVENTORY,
                "TableName": "part",
            }),
            format!("{RELAY_PREFIX}{LAMBDA_FUNCTION_EXCEPTION}: Table not found: part"),
        ),
        (
            "a listing of a database the connector does not hold",
            "ListTableMetadata",
            json!({ "CatalogName": "raising_catalog", "DatabaseName": "nowhere" }),
            format!("{RELAY_PREFIX}{LAMBDA_FUNCTION_EXCEPTION}: Schema not found: nowhere"),
        ),
        (
            "a catalog naming a function Lambda does not hold",
            "GetTableMetadata",
            json!({
                "CatalogName": "absent_catalog",
                "DatabaseName": INVENTORY,
                "TableName": "parts",
            }),
            // AWS Lambda states the function it holds none of by the qualified ARN the
            // invocation addressed, which is the unpublished version every unqualified
            // invocation resolves to.
            format!(
                "{RELAY_PREFIX}{RESOURCE_NOT_FOUND_EXCEPTION}: Function not found: \
                 {absent}:$LATEST"
            ),
        ),
    ];
    for (case, operation, request, expected) in rows {
        let (status, refused) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the read must be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "MetadataException",
            "case {case:?}: expected MetadataException, got {refused}"
        );
        let reported = message(&refused);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
        // Nothing about the invoked function belongs in the sentence, and neither does the
        // class the handler raised INSIDE the run: that one stays in the function.
        assert!(
            !reported.contains(&function)
                && !reported.contains("raising-connector")
                && !reported.contains(RAISED_TYPE),
            "case {case:?}: the refusal must state only the exception, got {reported:?}"
        );
    }

    // The catalog is not refused as a whole: the table the connector DOES describe is still
    // served through the same catalog.
    let (status, served) = call(
        &router,
        "GetTableMetadata",
        &json!({
            "CatalogName": "raising_catalog",
            "DatabaseName": INVENTORY,
            "TableName": "parts",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the described table must still be served, got {status} with {served}"
    );
}
