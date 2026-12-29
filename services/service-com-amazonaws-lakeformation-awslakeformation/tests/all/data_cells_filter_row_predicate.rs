// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the two things a data cells filter's ROW half is held to: the columns
//! its predicate may address, and the version an update of it may state.
//!
//! The rules under test:
//!
//! 1. **A `RowFilter$FilterExpression` is "a PartiQL predicate" over the rows of ONE Data
//!    Catalog table, so every column the predicate addresses is a column the catalog records for
//!    that table; a predicate naming one it does not is refused with HTTP 400
//!    `InvalidInputException`, by the create and the update alike, and nothing is persisted for
//!    it. Which names a predicate ADDRESSES is what it writes as identifiers: a string literal
//!    that happens to spell a name and the name of a function it calls address no column, and a
//!    qualified dot-delimited path addresses its outermost attribute. The same request is served
//!    once the catalog records the column.**
//!
//! 2. **`DataCellsFilter$VersionId` is "the ID of the data cells filter version", a counter the
//!    service assigns, so an update that STATES one states the version it read the filter at: a
//!    value other than the version the stored filter carries says the filter moved on since, and
//!    the update is refused with HTTP 400 `ConcurrentModificationException` with the stored
//!    filter left exactly as it stands. An update stating no version asks for no such check and
//!    is applied.**
//!
//! The rows of each table differ along what its rule generalises over: for the first, the FORM
//! of the predicate (a comparison, a conjunction, a quoted identifier, a nested attribute, a
//! function call, a membership test, a literal spelling a column name) and whether the column it
//! addresses is one the table has; for the second, which version an update states relative to
//! the one the filter carries — the first, one behind, one ahead, a value that is no number, and
//! the current one after an update has moved it.
//!
//! The columns belong to GLUE, so the catalog is seeded through Glue's own wire API, exactly as
//! the column suite beside this one does.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::glue_catalog::{
    account_catalog, create_database, create_table_with_input, emulator, error_code,
    lake_formation as call, update_table_with_input,
};

/// The database the seeded catalog holds.
const DATABASE: &str = "sales";

/// The table every predicate below is judged against.
const TABLE: &str = "orders";

/// What a filter whose row predicate addresses a column the table does not have is refused
/// with: wholly fixed text naming the part of the filter the service read.
///
/// Spelled out here rather than read back out of the crate, so the suite and the service cannot
/// drift into agreeing on the wrong sentence.
const ROW_FILTER_COLUMN_DOES_NOT_EXIST: &str =
    "One or more columns in the row filter does not exist.";

/// What an update stating a version other than the stored filter's is refused with.
const MODIFIED_CONCURRENTLY: &str = "Stale version id provided.";

/// What a read of a filter the store does not hold answers.
const ENTITY_NOT_FOUND: &str = "Entity Not Found";

/// An emulator whose Data Catalog holds [`TABLE`] with the columns a predicate may address.
async fn seeded_catalog() -> MultiServiceRouter {
    let router = emulator();
    create_database(&router, DATABASE).await;
    create_table_with_input(
        &router,
        DATABASE,
        &json!({
            "Name": TABLE,
            "StorageDescriptor": {
                "Columns": [
                    { "Name": "order_id", "Type": "string" },
                    { "Name": "amount", "Type": "double" },
                    { "Name": "region", "Type": "string" },
                    { "Name": "address", "Type": "struct<zip:string>" },
                ],
            },
            // A table's columns are the ones its schema declares AND the ones it is
            // partitioned by, so a predicate may name either.
            "PartitionKeys": [{ "Name": "dt", "Type": "string" }],
        }),
    )
    .await;
    router
}

/// The `TableData` of a filter named `name` whose row predicate is `expression`.
fn filter(name: &str, expression: &str) -> Value {
    json!({
        "TableCatalogId": account_catalog(),
        "DatabaseName": DATABASE,
        "TableName": TABLE,
        "Name": name,
        "ColumnNames": ["order_id"],
        "RowFilter": { "FilterExpression": expression },
    })
}

/// The `GetDataCellsFilter` request that addresses the filter `table_data` describes.
fn locator(table_data: &Value) -> Value {
    json!({
        "TableCatalogId": table_data["TableCatalogId"],
        "DatabaseName": table_data["DatabaseName"],
        "TableName": table_data["TableName"],
        "Name": table_data["Name"],
    })
}

/// The `Message` a response carries, or `""` when it carries none.
fn message(payload: &Value) -> String {
    payload
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_row_predicate_may_address_only_the_tables_own_columns() {
    // (case, the predicate, whether the table's columns admit it)
    let cases: [(&str, &str, bool); 15] = [
        ("a comparison on a column it has", "amount > 10", true),
        (
            "a comparison on a column it does not have",
            "discount > 10",
            false,
        ),
        (
            "a conjunction whose second term names no column of it",
            "amount > 10 AND discount > 1",
            false,
        ),
        (
            "a conjunction of two columns it has",
            "amount > 10 AND region = 'us'",
            true,
        ),
        (
            "a quoted identifier naming a column it has",
            "\"region\" = 'us'",
            true,
        ),
        (
            "a quoted identifier naming a column it does not have",
            "\"country\" = 'us'",
            false,
        ),
        (
            "a nested attribute of a column it has",
            "\"address\".\"zip\" = '98101'",
            true,
        ),
        (
            "a nested attribute of a column it does not have",
            "\"shipping\".\"zip\" = '98101'",
            false,
        ),
        (
            // The value compared against is a literal, not a name: a predicate that happens
            // to compare a column with text spelling another column's name addresses one
            // column.
            "a literal spelling a name the table does not have",
            "region = 'country'",
            true,
        ),
        (
            "a function over a column it has",
            "lower(region) = 'us'",
            true,
        ),
        (
            "a function over a column it does not have",
            "lower(country) = 'us'",
            false,
        ),
        (
            "a membership test over a column it has",
            "region IN ('us', 'eu')",
            true,
        ),
        (
            "a path qualified by the table itself",
            "orders.amount > 10",
            true,
        ),
        (
            "a path qualified by the table naming a column it does not have",
            "orders.discount > 10",
            false,
        ),
        (
            // A partition key is a column of the table too.
            "a comparison on a column the table is partitioned by",
            "dt = '2024-01-01'",
            true,
        ),
    ];

    let router = seeded_catalog().await;
    for (index, (case, expression, admitted)) in cases.iter().enumerate() {
        let table_data = filter(&format!("row-{index}"), expression);
        let (status, payload) =
            call(&router, "CreateDataCellsFilter", &json!({ "TableData": table_data })).await;
        if *admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: every column the predicate addresses is one the table has, so \
                 the create must be served, got {status} {payload:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {payload:?}"
        );
        assert_eq!(
            error_code(&payload),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {payload:?}"
        );
        assert_eq!(
            message(&payload),
            ROW_FILTER_COLUMN_DOES_NOT_EXIST,
            "case {case:?}: expected {ROW_FILTER_COLUMN_DOES_NOT_EXIST:?}, got {payload:?}"
        );
        // A refused create persists nothing: the filter it named is not in the store.
        let (status, read) = call(&router, "GetDataCellsFilter", &locator(&table_data)).await;
        assert_eq!(
            (status, message(&read).as_str()),
            (400, ENTITY_NOT_FOUND),
            "case {case:?}: a refused create must store no filter, got {status} {read:?}"
        );
    }
}

#[tokio::test]
async fn the_same_predicate_is_served_once_the_table_records_the_column() {
    let case = "a predicate over a column the catalog adds";
    let router = seeded_catalog().await;
    let table_data = filter("pending-column", "discount > 0");

    let (status, payload) =
        call(&router, "CreateDataCellsFilter", &json!({ "TableData": table_data })).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the table has no such column yet, so the create must be refused, got \
         {status} {payload:?}"
    );

    // Glue adds the column — the same table, one column wider.
    update_table_with_input(
        &router,
        DATABASE,
        &json!({
            "Name": TABLE,
            "StorageDescriptor": {
                "Columns": [
                    { "Name": "order_id", "Type": "string" },
                    { "Name": "amount", "Type": "double" },
                    { "Name": "region", "Type": "string" },
                    { "Name": "address", "Type": "struct<zip:string>" },
                    { "Name": "discount", "Type": "double" },
                ],
            },
        }),
    )
    .await;

    let (status, payload) =
        call(&router, "CreateDataCellsFilter", &json!({ "TableData": table_data })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the column is now the table's own, so the same create must be served, \
         got {status} {payload:?}"
    );
}

#[tokio::test]
async fn an_update_stating_a_stale_version_is_refused() {
    let router = seeded_catalog().await;
    let created = filter("versioned", "amount > 0");
    let (status, payload) =
        call(&router, "CreateDataCellsFilter", &json!({ "TableData": created })).await;
    assert_eq!(
        status, 200,
        "case \"seed\": expected 200, got {status} {payload:?}"
    );

    // An update that states the version the stored filter carries is applied, and the version
    // it leaves behind is the next one — which is what makes the value the first update stated
    // stale for the second.
    let update = |version: Option<&str>, expression: &str| {
        let mut table_data = filter("versioned", expression);
        if let Some(version) = version {
            table_data["VersionId"] = json!(version);
        }
        table_data
    };

    // (case, the version the update states, whether the update is applied)
    //
    // Every refusal row runs first, so each is judged against a filter still at the version
    // its create assigned; the two rows that ARE applied come last, each moving the stored
    // version on by one.
    let cases: [(&str, Option<&str>, bool); 5] = [
        ("a version one ahead of the stored one", Some("2"), false),
        ("a version well past the stored one", Some("97"), false),
        ("a value that is no version this service assigns", Some("v1"), false),
        ("the version the stored filter carries", Some("1"), true),
        ("no version at all", None, true),
    ];
    for (case, version, applied) in cases {
        let (status, payload) = call(
            &router,
            "UpdateDataCellsFilter",
            &json!({ "TableData": update(version, "amount > 5") }),
        )
        .await;
        if applied {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be applied, got {status} {payload:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {payload:?}"
        );
        assert_eq!(
            error_code(&payload),
            "ConcurrentModificationException",
            "case {case:?}: expected ConcurrentModificationException, got {payload:?}"
        );
        assert_eq!(
            message(&payload),
            MODIFIED_CONCURRENTLY,
            "case {case:?}: expected {MODIFIED_CONCURRENTLY:?}, got {payload:?}"
        );
        // A refused update changes nothing: the stored filter is the one the create wrote,
        // still at its first version.
        let (status, read) = call(&router, "GetDataCellsFilter", &locator(&created)).await;
        assert_eq!(
            (
                status,
                read.pointer("/DataCellsFilter/VersionId")
                    .and_then(Value::as_str),
                read.pointer("/DataCellsFilter/RowFilter/FilterExpression")
                    .and_then(Value::as_str),
            ),
            (200, Some("1"), Some("amount > 0")),
            "case {case:?}: the stored filter must be unchanged, got {status} {read:?}"
        );
    }

    // After the two applied updates the filter is at version 3, so the version the first of
    // them stated is stale now: the check is against what the filter CARRIES, not against any
    // fixed value.
    let (status, payload) = call(
        &router,
        "UpdateDataCellsFilter",
        &json!({ "TableData": update(Some("1"), "amount > 9") }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, "ConcurrentModificationException"),
        "case \"the version the filter has moved past\": expected a refusal, got {status} \
         {payload:?}"
    );
    let (status, read) = call(&router, "GetDataCellsFilter", &locator(&created)).await;
    assert_eq!(
        (
            status,
            read.pointer("/DataCellsFilter/VersionId")
                .and_then(Value::as_str),
        ),
        (200, Some("3")),
        "case \"the version the filter has moved past\": two updates were applied, so the \
         filter is at its third version, got {status} {read:?}"
    );
}
