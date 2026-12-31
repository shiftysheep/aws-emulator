// SPDX-License-Identifier: CC0-1.0

//! Many HIGH-RESOLUTION series read over a range that reaches exactly as far back as that
//! granularity is held for.
//!
//! The rule under test: **a request whose queries ask for more slots than one page's datapoint
//! budget carries is PAGED, and the pages together deliver every published point exactly once** —
//! the budget is spent on the `Period` slots of the requested range across the request's queries in
//! order, a query with range left on a page reports `PartialData`, and the page that leaves any of
//! the range unanswered hands back the token the next one resumes at ("The maximum number of data
//! points the request should return before paginating. If you omit this, the default of 100,800 is
//! used.", `smithy_query(query="doc",shape="GetMetricDataInput",member="MaxDatapoints")`;
//! "`PartialData` means that an incomplete set of data points were returned. You can use the
//! `NextToken` value that was returned and repeat your request to get more data points.",
//! `MetricDataResult$StatusCode`).
//!
//! The range here reaches back exactly as far as a sub-minute granularity is held for ("Data points
//! with a period of less than 60 seconds are available for 3 hours",
//! `GetMetricStatisticsInput$Period`), which is the case a client sizing a high-resolution read
//! asks for: every point inside it is still readable, so a budget that does not cover the whole
//! range must PAGE rather than drop the queries it did not reach.
//!
//! The rows differ along how many queries the request carries — one more than the budget covers,
//! and one fewer — because that is what decides whether a page is handed back at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, now_secs, ok};

/// The namespace every series of this suite is published under.
const NAMESPACE: &str = "Custom/HighResolutionPages";

/// How far back the range reaches: exactly the span a sub-minute granularity is held for.
const WINDOW_SECS: f64 = 3.0 * 60.0 * 60.0;

/// The datapoints one page of this operation answers with, which is also the default budget a
/// request naming no `MaxDatapoints` takes ("a total of as many as 100,800 data points",
/// `smithy_query(query="doc",shape="GetMetricData")`).
const PAGE_DATAPOINTS: usize = 100_800;

/// How many pages one read may follow before the suite calls paging non-terminating.
const MAX_PAGES: usize = 8;

/// One `MetricStat` query over the `Slot<n>` series of the row `row`, folded at one second.
fn query(row: usize, index: usize) -> Value {
    json!({
        "Id": format!("s{index}"),
        "MetricStat": {
            "Metric": {"Namespace": NAMESPACE, "MetricName": format!("Row{row}Slot{index}")},
            "Period": 1,
            "Stat": "Sum",
        },
    })
}

/// Publish one high-resolution point per series of the row `row`, each at its own second inside
/// the range.
async fn publish(router: &MultiServiceRouter, row: usize, count: usize, now: f64) {
    let data: Vec<Value> = (0..count)
        .map(|index| {
            #[allow(clippy::cast_precision_loss)]
            let offset = index as f64;
            json!({
                "MetricName": format!("Row{row}Slot{index}"),
                "Timestamp": now - 30.0 + offset,
                "Value": 10.0 + offset,
                "Unit": "Count",
                "StorageResolution": 1,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// Read `request` to exhaustion, following its `NextToken`: one entry per page, each holding the
/// `(Id, StatusCode, values)` of every result that page carried, beside whether that page handed
/// back a token.
async fn paged(
    router: &MultiServiceRouter,
    request: &Value,
) -> Vec<(Vec<(String, String, Vec<f64>)>, bool)> {
    let mut pages = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut page = request.clone();
        if let Some(carried) = token.as_ref() {
            page["NextToken"] = json!(carried);
        }
        let answered = ok(router, "GetMetricData", &page).await;
        let results: Vec<(String, String, Vec<f64>)> = answered
            .get("MetricDataResults")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("GetMetricData returns MetricDataResults, got {answered}"))
            .iter()
            .map(|result| {
                (
                    result
                        .get("Id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    result
                        .get("StatusCode")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    result
                        .get("Values")
                        .and_then(Value::as_array)
                        .map(|values| values.iter().filter_map(Value::as_f64).collect())
                        .unwrap_or_default(),
                )
            })
            .collect();
        token = answered
            .get("NextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        pages.push((results, token.is_some()));
        if token.is_none() {
            return pages;
        }
    }
    panic!("paging did not terminate inside {MAX_PAGES} pages");
}

/// RULE: every point published into the range comes back exactly once, paged when the request asks
/// for more slots than one page's budget carries and unpaged when it does not.
#[tokio::test]
async fn high_resolution_series_over_the_whole_window_are_delivered_across_pages() {
    let router = build_router();
    let now = now_secs().floor();

    // (case, how many queries the request carries, whether its slots fit one page). One query asks
    // for one slot per second of the range, so the rows sit either side of the page's own budget.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let slots_per_query = WINDOW_SECS as usize;
    let fitting = PAGE_DATAPOINTS / slots_per_query;
    let rows: [(&str, usize, bool); 2] = [
        ("one query more than the budget covers", fitting + 1, false),
        ("one query fewer", fitting, true),
    ];

    for (row, (case, queries, fits)) in rows.into_iter().enumerate() {
        publish(&router, row, queries, now).await;
        let request = json!({
            "MetricDataQueries": (0..queries).map(|index| query(row, index)).collect::<Vec<Value>>(),
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + 1.0,
            "ScanBy": "TimestampDescending",
        });
        let pages = paged(&router, &request).await;

        // Every published point, once: the series each query asked for, reassembled across the
        // pages the read handed back.
        let mut delivered: Vec<(String, Vec<f64>)> = Vec::new();
        for (results, _) in &pages {
            for (id, _status, values) in results {
                let carried = match delivered.iter_mut().find(|(held, _)| held == id) {
                    Some((_, carried)) => carried,
                    None => {
                        delivered.push((id.clone(), Vec::new()));
                        &mut delivered.last_mut().expect("the entry just pushed").1
                    }
                };
                carried.extend(values.iter().copied());
            }
        }
        delivered.sort_by(|(left, _), (right, _)| left.cmp(right));
        #[allow(clippy::cast_precision_loss)]
        let expected: Vec<(String, Vec<f64>)> = {
            let mut rows: Vec<(String, Vec<f64>)> = (0..queries)
                .map(|index| (format!("s{index}"), vec![10.0 + index as f64]))
                .collect();
            rows.sort_by(|(left, _), (right, _)| left.cmp(right));
            rows
        };
        assert_eq!(
            delivered, expected,
            "case {case:?}: expected every published point once, got {delivered:?}"
        );

        // A request whose slots fit one page is answered in one page, with no token and every
        // result `Complete`; one that does not is paged, and the page that leaves range unanswered
        // reports a query still working through it.
        let (first, handed_back) = pages.first().expect("a read answers at least one page");
        assert_eq!(
            *handed_back, !fits,
            "case {case:?}: expected a NextToken: {}, got {handed_back} from {} page(s)",
            !fits,
            pages.len()
        );
        let statuses: Vec<&str> = first
            .iter()
            .map(|(_, status, _)| status.as_str())
            .collect();
        if fits {
            assert!(
                statuses.iter().all(|status| *status == "Complete"),
                "case {case:?}: expected every result Complete, got {statuses:?}"
            );
        } else {
            assert!(
                statuses.contains(&"PartialData"),
                "case {case:?}: expected a result still working through the range, got \
                 {statuses:?}"
            );
            let (last, token) = pages.last().expect("a paged read answers a last page");
            assert!(
                !token
                    && last
                        .iter()
                        .all(|(_, status, _)| status == "Complete"),
                "case {case:?}: expected the last page to finish every result it carries, got \
                 {last:?} with a token: {token}"
            );
        }
    }
}
