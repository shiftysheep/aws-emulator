// SPDX-License-Identifier: CC0-1.0

//! The request id a refusal of this service STATES, against the one its response REPORTS.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is what a `glue` client observes: the `x-amzn-requestid` header an SDK surfaces as
//! the call's response metadata, beside the `Message` that SDK hands its caller.
//!
//! The rule under test: a refusal whose message closes with this service's diagnostic clause
//! — ` (Service: glue; Status Code: <status>; Error Code: <code>; Request ID: <id>;
//! Proxy: null)` — states in that clause the id of the RESPONSE carrying it, so a client
//! reading the id out of the message and one reading it off the response metadata see one
//! value. A clause naming ANOTHER component, which this service surfaces the refusal of,
//! names that component's own answer and therefore a different id.
//!
//! The rows differ along what the rule generalises over: the refusal class (a request refused
//! on a value, a request refused on the addressed table's type, a miss), the status the clause
//! states, the operation answering it, and whether the message carries one clause or a
//! surfaced component's clause inside this service's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call_reported, emulator, ok, ACCOUNT_ID, REGION};

/// The header AWS reports a response's own request id in, and the name an SDK reads its
/// response metadata's request id off. Written out as the literal a client sees.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The component a clause names for a refusal THIS service raised.
const COMPONENT_GLUE: &str = "glue";

/// The component a clause names for the Data Catalog read this service surfaces the refusal
/// of, which is a different answer and so a different request.
const COMPONENT_DATA_CATALOG: &str = "AmazonDataCatalog";

/// The role a table-optimizer configuration passes to the service.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-table-optimizer";

/// The database both tables below live in.
const DATABASE: &str = "served_request_id_db";

/// The open-table-format table an optimizer can be registered on.
const ICEBERG_TABLE: &str = "iceberg_orders";

/// The Hive-style table no optimizer can be registered on.
const HIVE_TABLE: &str = "hive_orders";

/// Create the database and the two tables the rows address.
async fn seed(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": ICEBERG_TABLE,
                "StorageDescriptor": { "Location": "s3://lake/orders/" }
            },
            "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } }
        }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": HIVE_TABLE,
                "StorageDescriptor": { "Location": "s3://lake/hive-orders/" }
            }
        }),
    )
    .await;
}

/// A `CreateTableOptimizer` request for `table`, whose retention block states `run_rate` as
/// the interval the optimizer runs at.
fn retention_create(table: &str, run_rate: i64) -> Value {
    json!({
        "CatalogId": ACCOUNT_ID,
        "DatabaseName": DATABASE,
        "TableName": table,
        "Type": "retention",
        "TableOptimizerConfiguration": {
            "roleArn": ROLE_ARN,
            "enabled": false,
            "retentionConfiguration": { "icebergConfiguration": { "runRateInHours": run_rate } }
        }
    })
}

/// The address of one optimizer of `database`'s `table`.
fn optimizer_address(database: &str, table: &str) -> Value {
    json!({
        "CatalogId": ACCOUNT_ID,
        "DatabaseName": database,
        "TableName": table,
        "Type": "retention"
    })
}

/// One refused call of this service whose message carries a diagnostic clause.
struct Refusal {
    /// What this row varies; named in every assertion.
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The HTTP status the response comes back with.
    status: u16,
    /// Whether the message also carries the clause of the component whose refusal this
    /// service surfaces.
    surfaces_catalog: bool,
}

/// The refusal classes this service words with a clause of its own.
fn refusals() -> Vec<Refusal> {
    vec![
        Refusal {
            case: "a configuration stating an interval past the published bound",
            operation: "CreateTableOptimizer",
            request: retention_create(ICEBERG_TABLE, 169),
            status: 400,
            surfaces_catalog: false,
        },
        Refusal {
            case: "a configuration stating an interval below the published bound",
            operation: "CreateTableOptimizer",
            request: retention_create(ICEBERG_TABLE, 2),
            status: 400,
            surfaces_catalog: false,
        },
        Refusal {
            case: "a create on a table whose type cannot be optimized",
            operation: "CreateTableOptimizer",
            request: retention_create(HIVE_TABLE, 24),
            status: 400,
            surfaces_catalog: false,
        },
        Refusal {
            case: "a read of an optimizer the table does not carry",
            operation: "GetTableOptimizer",
            request: optimizer_address(DATABASE, ICEBERG_TABLE),
            status: 400,
            surfaces_catalog: false,
        },
        Refusal {
            case: "a delete of an optimizer the table does not carry",
            operation: "DeleteTableOptimizer",
            request: optimizer_address(DATABASE, ICEBERG_TABLE),
            status: 400,
            surfaces_catalog: false,
        },
        Refusal {
            case: "an address the catalog resolves to no table",
            operation: "GetTableOptimizer",
            request: optimizer_address(DATABASE, "no_such_table"),
            status: 400,
            surfaces_catalog: true,
        },
    ]
}

/// The request id the clause naming `component` states, read out of `message`.
///
/// The clause is
/// ` (Service: <component>; Status Code: <status>; Error Code: <code>; Request ID: <id>;
/// Proxy: null)`, so the id is what follows `Request ID: ` up to the clause's end. The
/// OUTERMOST clause of that component is read, which for this service's own is the one closing
/// the message.
fn clause_request_id(case: &str, message: &str, component: &str) -> String {
    let opening = format!(" (Service: {component}; ");
    let at = message.rfind(&opening).unwrap_or_else(|| {
        panic!("case {case}: expected a clause naming {component:?} in {message:?}")
    });
    let clause = &message[at..];
    let names = "Request ID: ";
    let from = clause.find(names).unwrap_or_else(|| {
        panic!("case {case}: expected {names:?} in the clause {clause:?} of {message:?}")
    }) + names.len();
    let to = clause[from..].find(';').unwrap_or_else(|| {
        panic!("case {case}: expected the clause {clause:?} of {message:?} to close the id")
    });
    clause[from..from + to].to_string()
}

/// RULE: this service's own diagnostic clause states the request id the response carrying it
/// reports, so one call names one request wherever a client reads that id.
#[tokio::test]
async fn a_refusals_own_clause_states_the_id_its_response_reports() {
    let router = emulator();
    seed(&router).await;

    for refusal in refusals() {
        let case = refusal.case;
        let (status, headers, body) =
            call_reported(&router, REGION, refusal.operation, &refusal.request).await;
        assert_eq!(
            status, refusal.status,
            "case {case}: expected HTTP {}, got {status} with {body}",
            refusal.status
        );
        let reported = headers
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the response to name its request in \
                     {REQUEST_ID_HEADER:?}, got none and the body {body}"
                )
            });
        let message = crate::wire::error_message(&body);
        let stated = clause_request_id(case, &message, COMPONENT_GLUE);
        assert_eq!(
            stated, reported,
            "case {case}: the clause must state the id the response reports ({reported:?}), got \
             {stated:?} in {message:?}"
        );
    }
}

/// RULE (the other half): a clause naming another component names THAT component's answer, so
/// its id is not the id this response reports.
#[tokio::test]
async fn a_surfaced_components_clause_names_its_own_answer() {
    let router = emulator();
    seed(&router).await;

    for refusal in refusals().into_iter().filter(|row| row.surfaces_catalog) {
        let case = refusal.case;
        let (_, headers, body) =
            call_reported(&router, REGION, refusal.operation, &refusal.request).await;
        let reported = headers
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case}: expected a reported request id, got {body}"));
        let message = crate::wire::error_message(&body);
        let surfaced = clause_request_id(case, &message, COMPONENT_DATA_CATALOG);
        assert_ne!(
            surfaced, reported,
            "case {case}: the surfaced component's clause must name its own answer, not this \
             response's {reported:?}, in {message:?}"
        );
        assert_eq!(
            clause_request_id(case, &message, COMPONENT_GLUE),
            reported,
            "case {case}: this service's own clause must still state {reported:?}, got \
             {message:?}"
        );
    }
}

/// RULE (the id is the CALL's): two calls refused the same way name two requests, in the
/// clause as in the header.
#[tokio::test]
async fn two_refusals_of_one_request_shape_name_two_requests() {
    let router = emulator();
    seed(&router).await;

    let mut stated: Vec<String> = Vec::new();
    for attempt in 1..=3 {
        let case = format!("attempt {attempt}");
        let (_, headers, body) = call_reported(
            &router,
            REGION,
            "CreateTableOptimizer",
            &retention_create(ICEBERG_TABLE, 169),
        )
        .await;
        let reported = headers
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case}: expected a reported request id, got {body}"));
        let message = crate::wire::error_message(&body);
        assert_eq!(
            clause_request_id(&case, &message, COMPONENT_GLUE),
            reported,
            "case {case}: the clause must state the id the response reports, got {message:?}"
        );
        stated.push(reported);
    }

    let mut distinct = stated.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        stated.len(),
        "case every refused call: expected one request id per call, got {stated:?}"
    );
}
