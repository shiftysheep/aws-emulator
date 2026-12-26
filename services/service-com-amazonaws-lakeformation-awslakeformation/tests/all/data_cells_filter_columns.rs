// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the COLUMNS a data cells filter may name.
//!
//! RULE: a data cells filter describes certain columns on certain rows OF one Data Catalog
//! table, so every column path its `TableData` names — in the explicit `ColumnNames` list or
//! in the `ColumnWildcard`'s `ExcludedColumnNames`, which target the same `ColumnNames` list
//! shape — has to name a column the catalog records for that table; one that does not is
//! refused with HTTP 400 `InvalidInputException` and the sentence for the list it was named
//! in, by the create and the update alike. The check comes BEFORE the filter's identity is
//! weighed against the store, so a repeat of a refused create draws the same refusal rather
//! than "already exists", nothing is persisted for it, and the create that sanitises its list
//! is served.
//!
//! The tables below span what the rule generalises over: which of the two lists names the
//! column, whether the column is one the table has, the casing a path names it in, a nested
//! attribute of a column the table has and of one it has not, a name no table can have (a
//! character outside the list element's own pattern), and the two kinds of table the catalog
//! records no columns for — one stored without a schema, and one it does not hold at all —
//! where nothing is known and so nothing is refused.
//!
//! The columns belong to GLUE, so the catalog is seeded through Glue's own wire API first,
//! exactly as the permission suites seed theirs.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::glue_catalog::{
    account_catalog, create_database, create_table, create_table_with_input, emulator, error_code,
    lake_formation as call,
};

/// The database the seeded catalog holds.
const DATABASE: &str = "sales";

/// The table whose schema every row below is judged against.
const TABLE: &str = "orders";

/// A table the catalog holds with NO schema at all, so it records no columns for it.
const SCHEMALESS_TABLE: &str = "returns";

/// A table the catalog does not hold.
const ABSENT_TABLE: &str = "nowhere";

/// What a filter naming a column the table does not have in the wildcard's exclusion list is
/// refused with: wholly fixed text, with nothing of the request in it.
///
/// Spelled out here rather than read back out of the crate, so the suite and the service
/// cannot drift into agreeing on the wrong sentence.
const EXCLUDED_DOES_NOT_EXIST: &str =
    "One or more columns in the exclude columns list does not exist.";

/// The refusal for the other list: an explicit `ColumnNames` naming a column the table does
/// not have. Its own sentence, which speaks of the filter rather than of a named list — not
/// the exclusion's sentence with a word swapped.
const INCLUDED_DOES_NOT_EXIST: &str = "One or more columns in the filter does not exist.";

/// What a read of a filter the store does not hold answers.
const ENTITY_NOT_FOUND: &str = "Entity Not Found";

/// An emulator whose Data Catalog holds [`TABLE`] with a schema, [`SCHEMALESS_TABLE`] without
/// one, and nothing under [`ABSENT_TABLE`].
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
                    { "Name": "card_number", "Type": "string" },
                    { "Name": "address", "Type": "struct<zip:string>" },
                ],
            },
        }),
    )
    .await;
    create_table(&router, DATABASE, SCHEMALESS_TABLE).await;
    router
}

/// The `TableData` a row names: `columns` is merged into the filter's own members.
fn filter(table: &str, name: &str, columns: Value) -> Value {
    let mut table_data = json!({
        "TableCatalogId": account_catalog(),
        "DatabaseName": DATABASE,
        "TableName": table,
        "Name": name,
        "RowFilter": { "AllRowsWildcard": {} },
    });
    if let Value::Object(members) = columns {
        for (member, value) in members {
            table_data[member] = value;
        }
    }
    table_data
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
async fn a_create_may_only_name_columns_the_table_has() {
    // (case, the filter the create names, the refusal it draws — `None` for a filter the
    // table can carry).
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "an exclusion of a column the table has",
            filter(
                TABLE,
                "no-card",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["card_number"] } }),
            ),
            None,
        ),
        (
            "an exclusion of a column the table does not have",
            filter(
                TABLE,
                "no-ssn",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["ssn"] } }),
            ),
            Some(EXCLUDED_DOES_NOT_EXIST),
        ),
        (
            // One bad name in a list of otherwise good ones refuses the whole list.
            "one unknown name beside columns the table has",
            filter(
                TABLE,
                "mixed-exclusions",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["card_number", "ssn"] } }),
            ),
            Some(EXCLUDED_DOES_NOT_EXIST),
        ),
        (
            // `ColumnNames`' element pattern stops below this byte, so a name carrying one
            // can name no column of any table.
            "an exclusion carrying a character no column name may carry",
            filter(
                TABLE,
                "control-byte",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["card_number\u{1}"] } }),
            ),
            Some(EXCLUDED_DOES_NOT_EXIST),
        ),
        (
            "an exclusion naming the column in another casing",
            filter(
                TABLE,
                "cased-exclusion",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["Card_Number"] } }),
            ),
            None,
        ),
        (
            "a bare wildcard, which names no column at all",
            filter(TABLE, "every-column", json!({ "ColumnWildcard": {} })),
            None,
        ),
        (
            "an explicit list of columns the table has",
            filter(
                TABLE,
                "two-columns",
                json!({ "ColumnNames": ["order_id", "amount"] }),
            ),
            None,
        ),
        (
            "an explicit list naming a column the table does not have",
            filter(
                TABLE,
                "unknown-column",
                json!({ "ColumnNames": ["order_id", "ssn"] }),
            ),
            Some(INCLUDED_DOES_NOT_EXIST),
        ),
        (
            // The nested attributes live inside the outermost one's value, so the column the
            // table has to have is the path's first segment.
            "a nested attribute of a column the table has",
            filter(
                TABLE,
                "nested-attribute",
                json!({ "ColumnNames": ["\"address\".\"zip\""] }),
            ),
            None,
        ),
        (
            "a nested attribute of a column the table does not have",
            filter(
                TABLE,
                "nested-unknown",
                json!({ "ColumnNames": ["\"shipping\".\"zip\""] }),
            ),
            Some(INCLUDED_DOES_NOT_EXIST),
        ),
        (
            "an exclusion of a nested attribute of a column the table has",
            filter(
                TABLE,
                "nested-exclusion",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["\"address\".\"zip\""] } }),
            ),
            None,
        ),
        (
            // The catalog records no columns for a table stored without a schema, so nothing
            // is known about what it has and nothing is refused.
            "a table the catalog records no columns for",
            filter(
                SCHEMALESS_TABLE,
                "no-schema",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["ssn"] } }),
            ),
            None,
        ),
        (
            "a table the catalog does not hold at all",
            filter(
                ABSENT_TABLE,
                "no-table",
                json!({ "ColumnNames": ["whatever"] }),
            ),
            None,
        ),
    ];

    let router = seeded_catalog().await;
    for (case, table_data, refusal) in &cases {
        let (status, payload) =
            call(&router, "CreateDataCellsFilter", &json!({ "TableData": table_data })).await;
        let (read_status, read) = call(&router, "GetDataCellsFilter", &locator(table_data)).await;
        match refusal {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be served with 200, got {status} \
                     {payload:?}"
                );
                // A served create persists the filter: the read answers it.
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: expected the stored filter to read back, got {read_status} \
                     {read:?}"
                );
            }
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the create to be refused with 400, got {status} \
                     {payload:?}"
                );
                let code = error_code(&payload);
                assert_eq!(
                    code, "InvalidInputException",
                    "case {case:?}: expected InvalidInputException, got {code:?} {payload:?}"
                );
                let said = message(&payload);
                assert_eq!(
                    &said, expected,
                    "case {case:?}: expected {expected:?}, got {said:?} {payload:?}"
                );
                // A refused create persists nothing: the filter it named is not in the store.
                assert_eq!(
                    (read_status, error_code(&read).as_str()),
                    (400, "EntityNotFoundException"),
                    "case {case:?}: expected a refused create to persist nothing, got \
                     {read_status} {read:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_refused_create_leaves_the_name_free_for_a_valid_one() {
    let router = seeded_catalog().await;
    let invalid = filter(
        TABLE,
        "no-card",
        json!({ "ColumnWildcard": { "ExcludedColumnNames": ["card_number\u{1}"] } }),
    );

    // The first create and a repeat of it are refused for the SAME reason: the exclusion
    // names no column of the table, and nothing was stored for the name to be taken by.
    for attempt in ["the first create", "a repeat of the same create"] {
        let (status, payload) =
            call(&router, "CreateDataCellsFilter", &json!({ "TableData": invalid })).await;
        assert_eq!(
            (status, error_code(&payload).as_str(), message(&payload).as_str()),
            (400, "InvalidInputException", EXCLUDED_DOES_NOT_EXIST),
            "case {attempt:?}: expected the invalid exclusion to be refused, got {status} \
             {payload:?}"
        );
    }

    // And a read of it reports the absence rather than a filter.
    let (status, payload) = call(&router, "GetDataCellsFilter", &locator(&invalid)).await;
    assert_eq!(
        (status, error_code(&payload).as_str(), message(&payload).as_str()),
        (400, "EntityNotFoundException", ENTITY_NOT_FOUND),
        "case \"a read of the refused filter\": expected the absence, got {status} {payload:?}"
    );

    // The create that names a column the table HAS is the one the service serves, under the
    // very name the refused creates asked for.
    let valid = filter(
        TABLE,
        "no-card",
        json!({ "ColumnWildcard": { "ExcludedColumnNames": ["card_number"] } }),
    );
    let (status, payload) =
        call(&router, "CreateDataCellsFilter", &json!({ "TableData": valid })).await;
    assert_eq!(
        status, 200,
        "case \"the create with a column the table has\": expected 200, got {status} {payload:?}"
    );

    // What it reads back is the filter that was ACCEPTED — the sanitised exclusion, the first
    // version, and the empty `ColumnNames` of a filter that names its columns by the wildcard.
    let (status, payload) = call(&router, "GetDataCellsFilter", &locator(&valid)).await;
    let expected = json!({
        "TableCatalogId": account_catalog(),
        "DatabaseName": DATABASE,
        "TableName": TABLE,
        "Name": "no-card",
        "ColumnNames": [],
        "ColumnWildcard": { "ExcludedColumnNames": ["card_number"] },
        "RowFilter": { "FilterExpression": "TRUE", "AllRowsWildcard": {} },
        "VersionId": "1",
    });
    let actual = payload.get("DataCellsFilter").cloned().unwrap_or(Value::Null);
    assert_eq!(
        (status, &actual),
        (200, &expected),
        "case \"the accepted filter read back\": expected {expected:?}, got {status} {actual:?}"
    );
}

/// Which SENTENCE a refusal carries turns on the LIST the unknown name was in and on nothing
/// else: the same name in the explicit list and in the wildcard's exclusions draws the two
/// different sentences, and neither is the other with a word swapped.
#[tokio::test]
async fn the_refusal_sentence_turns_on_which_list_named_the_column() {
    // Names no table can have, spanning what the names differ in: a plain one, a nested
    // attribute of a column that is not there, a long one, one that differs from a real column
    // only in casing of a name the table lacks, and one carrying a byte below the range
    // `ColumnNames`' elements admit.
    let offending: [(&str, &str); 5] = [
        ("a plain unknown column", "ssn"),
        ("a nested attribute of an unknown column", "\"shipping\".\"zip\""),
        ("a long unknown column", "a_column_this_table_has_never_had_under_any_name"),
        ("an unknown column in another casing", "SSN"),
        ("a name carrying a character no column may carry", "ssn\u{1}"),
    ];

    let router = seeded_catalog().await;
    let mut serial = 0;
    for (case, column) in offending {
        // (which list, the members that put the name in it, the sentence that list draws)
        let lists: [(&str, Value, &str); 2] = [
            (
                "the explicit ColumnNames list",
                json!({ "ColumnNames": ["order_id", column] }),
                INCLUDED_DOES_NOT_EXIST,
            ),
            (
                "the wildcard's ExcludedColumnNames list",
                json!({ "ColumnWildcard": { "ExcludedColumnNames": ["order_id", column] } }),
                EXCLUDED_DOES_NOT_EXIST,
            ),
        ];
        for (list, columns, expected) in lists {
            serial += 1;
            let name = format!("sentence-{serial}");
            let table_data = filter(TABLE, &name, columns);
            let (status, payload) =
                call(&router, "CreateDataCellsFilter", &json!({ "TableData": table_data })).await;
            assert_eq!(
                (status, error_code(&payload).as_str(), message(&payload).as_str()),
                (400, "InvalidInputException", expected),
                "case {case:?} in {list:?}: expected 400 InvalidInputException {expected:?}, got \
                 {status} {payload:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_may_only_name_columns_the_table_has() {
    let router = seeded_catalog().await;
    let stored = filter(TABLE, "updatable", json!({ "ColumnNames": ["order_id"] }));
    let (status, payload) =
        call(&router, "CreateDataCellsFilter", &json!({ "TableData": stored })).await;
    assert_eq!(
        status, 200,
        "case \"seed the filter\": expected 200, got {status} {payload:?}"
    );

    // (case, what the update names instead, the refusal it draws — `None` when the table can
    // carry it)
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "an update to other columns the table has",
            json!({ "ColumnNames": ["amount", "card_number"] }),
            None,
        ),
        (
            "an update to a column the table does not have",
            json!({ "ColumnNames": ["ssn"] }),
            Some(INCLUDED_DOES_NOT_EXIST),
        ),
        (
            "an update to a wildcard excluding a column the table has",
            json!({ "ColumnWildcard": { "ExcludedColumnNames": ["card_number"] } }),
            None,
        ),
        (
            "an update to a wildcard excluding a column the table does not have",
            json!({ "ColumnWildcard": { "ExcludedColumnNames": ["ssn"] } }),
            Some(EXCLUDED_DOES_NOT_EXIST),
        ),
    ];

    for (case, columns, refusal) in &cases {
        let mut table_data = json!({
            "TableCatalogId": account_catalog(),
            "DatabaseName": DATABASE,
            "TableName": TABLE,
            "Name": "updatable",
            "RowFilter": { "AllRowsWildcard": {} },
        });
        if let Value::Object(members) = columns.clone() {
            for (member, value) in members {
                table_data[member] = value;
            }
        }
        let (status, payload) =
            call(&router, "UpdateDataCellsFilter", &json!({ "TableData": table_data })).await;
        match refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served with 200, got {status} \
                 {payload:?}"
            ),
            Some(expected) => assert_eq!(
                (status, error_code(&payload).as_str(), message(&payload).as_str()),
                (400, "InvalidInputException", *expected),
                "case {case:?}: expected the update to be refused, got {status} {payload:?}"
            ),
        }
    }

    // The refusals changed nothing: the filter still carries what the last SERVED update
    // named — the wildcard excluding a column the table has, with the empty `ColumnNames`
    // beside it.
    let (status, payload) = call(
        &router,
        "GetDataCellsFilter",
        &locator(&filter(TABLE, "updatable", json!({}))),
    )
    .await;
    let columns = payload
        .get("DataCellsFilter")
        .and_then(|held| held.get("ColumnWildcard"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (status, &columns),
        (200, &json!({ "ExcludedColumnNames": ["card_number"] })),
        "case \"the filter after the updates\": expected the last served update's columns, got \
         {status} {payload:?}"
    );
}
