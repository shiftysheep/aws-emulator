// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `logGroupClass` filter of the log-group listings.
//!
//! The rule under test: two spellings of the model's `LogGroupClass` enum name ONE log class,
//! so a listing narrowed by either reports the groups created under both — "If you specify
//! either `INFREQUENT_ACCESS` or `ESSENTIALS`, the results include log groups in both the
//! Infrequent Access and Essentials log classes"
//! (`smithy_query(query="doc",shape="DescribeLogGroupsRequest",member="logGroupClass")`). Each
//! group still REPORTS the spelling it was created under: what the two spellings join is the
//! selection a filter makes, not the class a group carries.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response a handler does not actually compute cannot pass.
//!
//! The table spans what the rule generalises over: every class the model declares as the
//! filter, and each of the listings that take one.

use serde_json::json;

use crate::harness::Logs;

/// The reads that take a `logGroupClass` filter, and the member each answers its groups
/// under. Source: `smithy_query(query="operation",operation="DescribeLogGroups,ListLogGroups")`.
const LISTINGS: [(&str, &str); 2] = [
    ("DescribeLogGroups", "logGroups"),
    ("ListLogGroups", "logGroups"),
];

/// Every class the model's `LogGroupClass` enum declares, with the log group this suite
/// creates under it. Source:
/// `smithy_query(query="shape", shape="LogGroupClass")` — `DELIVERY`, `ESSENTIALS`,
/// `INFREQUENT_ACCESS`, `STANDARD`.
const CREATED: [(&str, &str); 4] = [
    ("STANDARD", "/class-filter/standard"),
    ("INFREQUENT_ACCESS", "/class-filter/infrequent-access"),
    ("ESSENTIALS", "/class-filter/essentials"),
    ("DELIVERY", "/class-filter/delivery"),
];

/// The `(name, logGroupClass)` pairs one listing reports, sorted by name.
async fn listed(
    logs: &Logs,
    operation: &str,
    member: &str,
    class: Option<&str>,
) -> Vec<(String, String)> {
    let mut body = json!({});
    if let Some(class) = class {
        body["logGroupClass"] = json!(class);
    }
    let page = logs.ok(operation, &body).await;
    let mut groups: Vec<(String, String)> = page[member]
        .as_array()
        .unwrap_or_else(|| panic!("{operation} reports a {member} list, got {page}"))
        .iter()
        .map(|group| {
            let value = |key: &str| {
                group[key]
                    .as_str()
                    .unwrap_or_else(|| panic!("a reported group carries {key}, got {group}"))
                    .to_string()
            };
            (value("logGroupName"), value("logGroupClass"))
        })
        .collect();
    groups.sort();
    groups
}

/// The groups of `classes`, as [`CREATED`] names them.
fn expected(classes: &[&str]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = CREATED
        .iter()
        .filter(|(class, _)| classes.contains(class))
        .map(|(class, name)| ((*name).to_string(), (*class).to_string()))
        .collect();
    pairs.sort();
    pairs
}

/// Each listing narrowed by a class reports the groups of every spelling that names that
/// class, and each group reports the spelling it was created under.
#[tokio::test]
async fn a_class_filter_selects_every_spelling_of_the_class_it_names() {
    let logs = Logs::new();
    for (class, name) in CREATED {
        logs.ok(
            "CreateLogGroup",
            &json!({"logGroupName": name, "logGroupClass": class}),
        )
        .await;
    }

    // Each row: the filter the listing names, and the classes its answer covers. The two
    // joined spellings select each other's groups; every other class selects its own alone.
    let rows: Vec<(&str, Option<&str>, Vec<&str>)> = vec![
        (
            "no-filter",
            None,
            vec!["STANDARD", "INFREQUENT_ACCESS", "ESSENTIALS", "DELIVERY"],
        ),
        ("standard", Some("STANDARD"), vec!["STANDARD"]),
        (
            "infrequent-access",
            Some("INFREQUENT_ACCESS"),
            vec!["INFREQUENT_ACCESS", "ESSENTIALS"],
        ),
        (
            "essentials",
            Some("ESSENTIALS"),
            vec!["INFREQUENT_ACCESS", "ESSENTIALS"],
        ),
        ("delivery", Some("DELIVERY"), vec!["DELIVERY"]),
    ];

    for (operation, member) in LISTINGS {
        for (case, filter, classes) in &rows {
            let got = listed(&logs, operation, member, *filter).await;
            let wanted = expected(classes);
            assert_eq!(
                got, wanted,
                "case {operation}/{case}: expected the groups of {classes:?}, got {got:?}"
            );
        }
    }
}

/// The aggregate summary counts log groups by the same filter: a log group this emulator's
/// API creates carries no data source, so no summary row counts one whichever class is asked
/// for — what is asserted here is that the filter changes nothing about that, which is what
/// keeps the three listings' readings of it together.
#[tokio::test]
async fn the_aggregate_summary_takes_the_same_class_filter() {
    const OP: &str = "ListAggregateLogGroupSummaries";

    let logs = Logs::new();
    for (class, name) in CREATED {
        logs.ok(
            "CreateLogGroup",
            &json!({"logGroupName": name, "logGroupClass": class}),
        )
        .await;
    }

    // Each row: the filter the summary is narrowed by. Source of the `groupBy` values:
    // `smithy_query(query="shape", shape="ListAggregateLogGroupSummariesGroupBy")`.
    let rows: Vec<(&str, Option<&str>)> = vec![
        ("no-filter", None),
        ("standard", Some("STANDARD")),
        ("infrequent-access", Some("INFREQUENT_ACCESS")),
        ("essentials", Some("ESSENTIALS")),
        ("delivery", Some("DELIVERY")),
    ];

    for (case, filter) in rows {
        let mut body = json!({"groupBy": "DATA_SOURCE_NAME_AND_TYPE"});
        if let Some(filter) = filter {
            body["logGroupClass"] = json!(filter);
        }
        let page = logs.ok(OP, &body).await;
        let summaries = page["aggregateLogGroupSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: {OP} reports a summary list, got {page}"))
            .clone();
        assert!(
            summaries.is_empty(),
            "case {case}: no log group here carries a data source to group by, got {summaries:?}"
        );
    }
}
