// SPDX-License-Identifier: CC0-1.0

//! The COLUMN SCHEMA a performance-monitor query reports its results under, driven
//! end to end over this service's own `restJson1` wire protocol.
//!
//! THE RULE asserted here: `GetQueryResultsPerformanceMonitor` reports the whole
//! ordered column list — every column named and typed — of the `queryType` its query
//! was STARTED with, whatever that start carried and however many rows the window
//! holds. The results are reported in a generic column-based format
//! (`smithy_query(query="shape",shape="QueryFields")`: "Generic column-based result
//! format. Column names are returned in 'fields', row data in 'data'. This allows
//! different QueryTypes to return different schemas without needing separate API
//! operations"), so a row is a POSITIONAL list of cells that only `fields` gives a
//! name and a type to: a schema left out of the answer leaves every cell unreadable,
//! and leaves a caller unable to discover which columns of that query type it may
//! filter on.
//!
//! The rows span what the rule generalizes over: the `limit` the start carried
//! (absent and each `QueryLimit` `@range` bound), the `filterParameters` it carried
//! (none, one, and the ten `FilterParameters` allows at most), the WIDTH of the
//! window, and the length of the monitor the query hangs off. A second table spans
//! the READ: a page size at each bound of `maxResults` and a cursor no page of these
//! results ever issued, because the columns describe the result SET and not the page
//! a request asked for.

use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{await_condition, recent_window, seconds_ago, Answer, Emulator, REGION};

/// The one value `PerformanceMonitorQueryType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorQueryType")`).
const QUERY_TYPE: &str = "TOP_PATHS";

/// The one value `PerformanceMonitorTargetType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
const TARGET_TYPE: &str = "AWS::EC2::VPC";

/// The columns a `TOP_PATHS` query reports, in order, each with the data type of its
/// cells.
///
/// The model declares the FORM of a column (`QueryField`: a `@required` `name` and a
/// `@required` `type`) but enumerates no query type's columns, so the list is the
/// schema the service reports for this query type. The three columns
/// `StartQueryPerformanceMonitor`'s own `filterParameters` documentation names as
/// the filterable fields of a top-paths query — `local_az_id`, `remote_az_id`,
/// `impact_level`
/// (`smithy_query(query="doc",shape="StartQueryPerformanceMonitorInput",member="filterParameters")`)
/// — are among them, which is what ties the schema back to the model.
const TOP_PATHS_SCHEMA: &[(&str, &str)] = &[
    ("local_az_id", "varchar"),
    ("local_region", "varchar"),
    ("remote_az_id", "varchar"),
    ("remote_region", "varchar"),
    ("remote_service_type", "varchar"),
    ("flow_type", "varchar"),
    ("bytes_in", "bigint"),
    ("bytes_out", "bigint"),
    ("traffic_volume", "bigint"),
    ("impact_score", "double"),
    ("impact_level", "varchar"),
    ("rtt_ms_avg", "double"),
    ("rtt_ms_p95", "double"),
    ("subnet_paths", "json"),
];

/// The columns a caller may filter a `TOP_PATHS` query on, which are columns of its
/// result set: the fields the operation's own documentation names, and the three the
/// behavioural check looks for by name.
const FILTERABLE_COLUMNS: &[&str] = &["local_az_id", "remote_az_id", "impact_level"];

/// [`TOP_PATHS_SCHEMA`] as the wire carries it.
fn expected_fields() -> Value {
    Value::Array(
        TOP_PATHS_SCHEMA
            .iter()
            .map(|(name, data_type)| json!({ "name": name, "type": data_type }))
            .collect(),
    )
}

/// A `PerformanceMonitorTarget` for the `index`-th VPC: `identifier` is an ARN of
/// 20..128 characters, as the member's own `@length` asks.
fn target(index: usize) -> Value {
    json!({
        "type": TARGET_TYPE,
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// A performance monitor named `name`, created and asserted.
async fn performance_monitor(emulator: &Emulator, name: &str, index: usize) {
    let created = emulator
        .create_performance_monitor(json!({
            "monitorName": name,
            "targets": [target(index)],
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case {name:?}: the performance monitor must be created, got {} with body {}",
        created.status, created.body
    );
}

/// A `filterParameters` entry on `field`, with `count` values.
fn filter(field: &str, count: usize) -> Value {
    json!({
        "field": field,
        "operator": "IN",
        "values": (0..count).map(|index| format!("usw2-az{index}")).collect::<Vec<_>>(),
    })
}

/// One start's body: a window `hours` wide ending an hour before the call, plus
/// whichever of `limit` and `filterParameters` the row carries.
fn start_body(hours: u64, limit: Option<i32>, filters: Vec<Value>) -> Value {
    let mut body = json!({
        "startTime": seconds_ago(Duration::from_secs((hours + 1) * 60 * 60)),
        "endTime": seconds_ago(Duration::from_secs(60 * 60)),
        "queryType": QUERY_TYPE,
    });
    if let Some(limit) = limit {
        body["limit"] = json!(limit);
    }
    if !filters.is_empty() {
        body["filterParameters"] = Value::Array(filters);
    }
    body
}

/// THE RULE on one answer: `fields` is the query type's whole ordered schema, and
/// every row of `data` carries exactly one cell per declared column.
fn assert_schema(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.member("fields"),
        &expected_fields(),
        "case {case:?}: expected the query type's column schema, got {:?}",
        answer.member("fields")
    );
    let names: Vec<String> = answer
        .member("fields")
        .as_array()
        .map(|fields| {
            fields
                .iter()
                .map(|field| field["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    for column in FILTERABLE_COLUMNS {
        assert!(
            names.iter().any(|name| name == column),
            "case {case:?}: expected the filterable column {column:?} among {names:?}"
        );
    }
    let rows = answer
        .member("data")
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a page of rows, got body {}", answer.body));
    for (index, row) in rows.iter().enumerate() {
        let cells = row
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: row {index} is a list of cells, got {row:?}"));
        assert_eq!(
            cells.len(),
            TOP_PATHS_SCHEMA.len(),
            "case {case:?}: row {index} carries one cell per column, got {row:?}"
        );
    }
}

/// Start one query and poll until it reports `SUCCEEDED`, which is when its results
/// are reported at all. Answers the minted `queryId`.
async fn start_and_settle(emulator: &Emulator, name: &str, case: &str, body: Value) -> String {
    let started = emulator.start_performance_query(name, body).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: the query must start, got {} with body {}",
        started.status, started.body
    );
    let query_id = started.text("queryId");
    assert!(
        !query_id.is_empty(),
        "case {case:?}: the start must mint a query id, got body {}",
        started.body
    );
    await_condition(
        || emulator.performance_query_status(name, &query_id),
        |read| read.text("status") == "SUCCEEDED",
        &format!("{case}: the query reaching SUCCEEDED"),
    )
    .await;
    query_id
}

#[tokio::test]
async fn every_top_paths_query_reports_its_query_types_column_schema() {
    let emulator = Emulator::new();
    let short_name = "schema-monitor".to_string();
    // `ResourceName` is `@length(1..255)`
    // (`smithy_query(query="shape",shape="ResourceName")`).
    let longest_name = "s".repeat(255);
    performance_monitor(&emulator, &short_name, 1).await;
    performance_monitor(&emulator, &longest_name, 2).await;

    let rows: Vec<(&str, &String, Value)> = vec![
        (
            "no limit and no filters",
            &short_name,
            start_body(1, None, Vec::new()),
        ),
        (
            "the smallest limit QueryLimit admits",
            &short_name,
            start_body(1, Some(1), Vec::new()),
        ),
        (
            "the largest limit QueryLimit admits",
            &short_name,
            start_body(1, Some(500), Vec::new()),
        ),
        (
            "one filter on a column of the result set",
            &short_name,
            start_body(1, Some(10), vec![filter("local_az_id", 1)]),
        ),
        (
            "the ten filters FilterParameters allows at most",
            &short_name,
            start_body(
                1,
                Some(10),
                (0..10)
                    .map(|index| {
                        filter(
                            FILTERABLE_COLUMNS[index % FILTERABLE_COLUMNS.len()],
                            if index == 0 { 10 } else { 1 },
                        )
                    })
                    .collect(),
            ),
        ),
        (
            "a window six days wide, near the far end of the look-back",
            &short_name,
            start_body(6 * 24, Some(10), Vec::new()),
        ),
        (
            "the longest monitor name the model admits",
            &longest_name,
            start_body(1, Some(10), Vec::new()),
        ),
    ];

    // Every start first, so the queries settle alongside one another rather than one
    // after the next.
    let mut started: Vec<(&str, &String, String)> = Vec::new();
    for (case, name, body) in rows {
        let query_id = start_and_settle(&emulator, name, case, body).await;
        started.push((case, name, query_id));
    }

    for (case, name, query_id) in &started {
        let results = emulator.performance_query_results(name, query_id, "").await;
        assert_schema(case, &results);
        // A read changes nothing a later reader sees.
        let again = emulator.performance_query_results(name, query_id, "").await;
        assert_eq!(
            again.body, results.body,
            "case {case:?}: two reads answer one body, got {} then {}",
            results.body, again.body
        );
    }
}

#[tokio::test]
async fn the_column_schema_describes_the_result_set_on_every_page_a_read_asks_for() {
    let emulator = Emulator::new();
    let name = "schema-paging-monitor";
    performance_monitor(&emulator, name, 3).await;
    let (start, end) = recent_window();
    let query_id = start_and_settle(
        &emulator,
        name,
        "the paged read",
        json!({
            "startTime": start,
            "endTime": end,
            "queryType": QUERY_TYPE,
        }),
    )
    .await;

    // `maxResults` is `@range(1..500)` on this operation
    // (`smithy_query(query="operation",operation="GetQueryResultsPerformanceMonitor")`),
    // and `nextToken` is an unconstrained `String`, so a cursor no page of these
    // results issued is answered rather than refused — with the columns of the
    // result set it names all the same.
    let reads: &[(&str, &str)] = &[
        ("no page members at all", ""),
        ("the page size the recorded call asked for", "?maxResults=100"),
        ("the smallest page size the range admits", "?maxResults=1"),
        ("the largest page size the range admits", "?maxResults=500"),
        ("a cursor no page of these results issued", "?nextToken=abcd"),
        (
            "a page size beside a cursor no page issued",
            "?maxResults=25&nextToken=abcd",
        ),
    ];

    for (case, query) in reads {
        let answer = emulator
            .performance_query_results(name, &query_id, query)
            .await;
        assert_schema(case, &answer);
        assert_eq!(
            answer.member("nextToken"),
            &Value::Null,
            "case {case:?}: a single-page answer carries no token onward, got {:?}",
            answer.member("nextToken")
        );
    }
}
