// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the data cells filter listing that NARROWS BY NOTHING.
//!
//! RULE: an optional member that only narrows a listing is, when the request leaves it out,
//! a narrowing the caller did not ask for — never invalid input. `ListDataCellsFilter$Table`
//! is such a member ("A table in the Glue Data Catalog.",
//! `smithy_query(query="doc",shape="ListDataCellsFilterRequest",member="Table")`, and no
//! member of `ListDataCellsFilterRequest` is `@required`), so a request that states no
//! `Table` is SERVED: HTTP 200, no error type, and a `DataCellsFilters` member that is
//! present — the empty list when nothing matches, since `DataCellsFilterList` carries no
//! length constraint — reporting every data cells filter of the caller's own Data Catalog,
//! the account-id default `CatalogIdString` documents ("The identifier for the Data Catalog.
//! By default, it is the account ID of the caller."), paged by `MaxResults` exactly as a
//! narrowed listing is.
//!
//! The rows differ along what the rule generalises over: how many filters the caller's
//! catalog holds (none, one, several), how they are spread over databases and tables,
//! whether another catalog holds filters the listing must NOT report, whether two of them
//! carry the same name, and the page size the walk is driven at (unstated, one, two, and the
//! published maximum `ListDataCellsFilter$MaxResults` is bounded by, `@range 1..1000`).
//!
//! The narrowed half of the same operation — which `Table` a STATED member has to name, and
//! what a listing of one table reports — is `catalog_identifier_validation.rs`'s and
//! `data_cells_filters.rs`'s.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The one copy of the harness this crate's suites share: the Glue+LakeFormation emulator,
// the `restJson1` wire path and the error-code extractor.
use crate::glue_catalog::{account_catalog, emulator, error_code, lake_formation_response};

/// The largest page this operation answers, which is the maximum its own `MaxResults`
/// admits (`smithy_query(query="shape",shape="PageSize")` reports `@range 1..1000`).
const MAX_PAGE: i64 = 1000;

/// One stored filter, as a `CreateDataCellsFilter` request writes it.
fn filter(catalog: &str, database: &str, table: &str, name: &str) -> Value {
    json!({
        "TableCatalogId": catalog,
        "DatabaseName": database,
        "TableName": table,
        "Name": name,
        "ColumnNames": ["order_id"],
        "RowFilter": { "AllRowsWildcard": {} },
    })
}

/// The request that addresses one stored filter, as the reader and the delete take it.
fn locator(table_data: &Value) -> Value {
    json!({
        "TableCatalogId": table_data["TableCatalogId"],
        "DatabaseName": table_data["DatabaseName"],
        "TableName": table_data["TableName"],
        "Name": table_data["Name"],
    })
}

/// Store `filters`, asserting the service accepted each one.
async fn seed(router: &MultiServiceRouter, case: &str, filters: &[Value]) {
    for table_data in filters {
        let (status, _error_type, payload) = lake_formation_response(
            router,
            "CreateDataCellsFilter",
            &json!({ "TableData": table_data }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create of {table_data:?} to answer 200, got {status} \
             {payload:?}"
        );
    }
}

/// Walk the listing `request` describes to exhaustion, answering the names it reported,
/// sorted.
///
/// Every page is held to the whole rule: 200, no error type, a `DataCellsFilters` member
/// that is PRESENT, and no more entries than the page size asked for. The walk is bounded by
/// `pages`, so a continuation token that never cleared fails the case instead of spinning.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    page_size: Option<i64>,
    pages: usize,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut exhausted = false;
    for _ in 0..pages {
        let mut page = request.clone();
        if let Some(size) = page_size {
            page["MaxResults"] = json!(size);
        }
        if let Some(resume) = &token {
            page["NextToken"] = json!(resume);
        }
        let (status, error_type, payload) =
            lake_formation_response(router, "ListDataCellsFilter", &page).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {page:?} to answer 200, got {status} {payload:?}"
        );
        let code = error_code(&payload);
        assert!(
            code.is_empty(),
            "case {case:?}: expected {page:?} to answer no error type, got {code:?} \
             ({error_type:?}) {payload:?}"
        );
        let reported = payload
            .get("DataCellsFilters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {page:?} to carry a DataCellsFilters list, got \
                     {payload:?}"
                )
            });
        if let Some(size) = page_size {
            assert!(
                reported.len() as i64 <= size,
                "case {case:?}: expected at most {size} filters a page, got {reported:?}"
            );
        }
        seen.extend(reported.iter().map(|entry| {
            entry
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        }));
        token = payload
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            exhausted = true;
            break;
        }
    }
    assert!(
        exhausted,
        "case {case:?}: expected the walk to end within {pages} pages, got the token {token:?} \
         after reporting {seen:?}"
    );
    seen.sort();
    seen
}

#[tokio::test]
async fn a_listing_that_states_no_table_is_served_whatever_the_catalog_holds() {
    // (case, the filters of the caller's catalog as (database, table, name), the filters
    // another catalog holds, the page size the walk is driven at)
    type Stored<'a> = Vec<(&'a str, &'a str, &'a str)>;
    let rows: Vec<(&str, Stored, Stored, Option<i64>)> = vec![
        ("nothing stored at all", Vec::new(), Vec::new(), None),
        (
            // The rolled-back-stack shape: the caller's catalog holds no filter while
            // another account's does, and the listing is an empty, successful page.
            "nothing of the caller's, two of another catalog's",
            Vec::new(),
            vec![("sales", "orders", "eu-only"), ("sales", "returns", "all")],
            None,
        ),
        (
            "one filter",
            vec![("sales", "orders", "eu-only")],
            Vec::new(),
            None,
        ),
        (
            "several filters, across two databases and three tables",
            vec![
                ("sales", "orders", "eu-only"),
                ("sales", "orders", "us-only"),
                ("sales", "returns", "all"),
                ("marketing", "leads", "all"),
            ],
            vec![("sales", "orders", "eu-only")],
            None,
        ),
        (
            // Two filters of the caller's catalog carrying the SAME name under different
            // tables: a listing of the catalog reports both, because a filter is identified
            // by its table as much as by its name.
            "two filters of one name under different tables",
            vec![("sales", "orders", "all"), ("sales", "returns", "all")],
            Vec::new(),
            None,
        ),
        (
            "several filters, a page at a time",
            vec![
                ("sales", "orders", "eu-only"),
                ("sales", "orders", "us-only"),
                ("sales", "returns", "all"),
            ],
            vec![("sales", "orders", "eu-only")],
            Some(1),
        ),
        (
            "several filters, two a page",
            vec![
                ("sales", "orders", "eu-only"),
                ("sales", "orders", "us-only"),
                ("sales", "returns", "all"),
            ],
            Vec::new(),
            Some(2),
        ),
        (
            "several filters, at the largest page the operation admits",
            vec![
                ("sales", "orders", "eu-only"),
                ("sales", "returns", "all"),
            ],
            Vec::new(),
            Some(MAX_PAGE),
        ),
    ];

    let catalog = account_catalog();
    let other = "444455556666";
    for (case, mine, theirs, page_size) in &rows {
        let router = emulator();
        let stored: Vec<Value> = mine
            .iter()
            .map(|(database, table, name)| filter(&catalog, database, table, name))
            .chain(
                theirs
                    .iter()
                    .map(|(database, table, name)| filter(other, database, table, name)),
            )
            .collect();
        seed(&router, case, &stored).await;

        let mut expected: Vec<String> = mine
            .iter()
            .map(|(_, _, name)| (*name).to_string())
            .collect();
        expected.sort();

        // One page per filter plus the page that reports the walk is over, which is the most
        // any page size can take.
        let pages = stored.len() + 2;
        let names = walk(&router, case, &json!({}), *page_size, pages).await;
        assert_eq!(
            names, expected,
            "case {case:?}: expected the unnarrowed listing to report every filter of the \
             caller's catalog {expected:?}, got {names:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_that_states_no_table_reports_a_filter_gone_once_it_is_deleted() {
    // The absence check the rule exists for: the same unnarrowed listing is answered over
    // whatever the catalog holds at the time, so a filter that has been deleted is reported
    // by neither the listing nor its own reader — and a catalog emptied of filters is an
    // empty, successful page rather than a refusal.
    let catalog = account_catalog();
    let router = emulator();
    let stored = [
        filter(&catalog, "sales", "orders", "eu-only"),
        filter(&catalog, "sales", "returns", "all"),
    ];
    seed(&router, "a filter deleted", &stored).await;

    let names = walk(&router, "before the deletes", &json!({}), None, 3).await;
    assert_eq!(
        names,
        vec!["all".to_string(), "eu-only".to_string()],
        "case \"before the deletes\": expected both stored filters, got {names:?}"
    );

    // Delete them one at a time; after each, the listing reports exactly what is left.
    let mut remaining: Vec<String> = vec!["all".to_string(), "eu-only".to_string()];
    for table_data in &stored {
        let name = table_data["Name"].as_str().unwrap_or_default().to_string();
        let (status, _error_type, payload) =
            lake_formation_response(&router, "DeleteDataCellsFilter", &locator(table_data)).await;
        assert_eq!(
            status, 200,
            "case \"delete {name}\": expected 200, got {status} {payload:?}"
        );
        remaining.retain(|left| *left != name);

        let case = format!("after deleting {name}");
        let names = walk(&router, &case, &json!({}), None, 3).await;
        assert_eq!(
            names, remaining,
            "case {case:?}: expected the listing to report {remaining:?}, got {names:?}"
        );

        // And the filter's own reader agrees it is gone, so the listing is not reporting
        // from a second copy of the store.
        let (status, _error_type, payload) =
            lake_formation_response(&router, "GetDataCellsFilter", &locator(table_data)).await;
        let code = error_code(&payload);
        assert_eq!(
            code, "EntityNotFoundException",
            "case {case:?}: expected the read of the deleted filter to answer \
             EntityNotFoundException, got {status} {code:?} {payload:?}"
        );
    }
}
