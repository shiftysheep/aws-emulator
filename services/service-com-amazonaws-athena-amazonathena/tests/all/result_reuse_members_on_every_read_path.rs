// SPDX-License-Identifier: CC0-1.0

//! The result-reuse members belong to the ONE `QueryExecution` projection, so every read path
//! that answers with that structure carries them.
//!
//! THE RULE UNDER TEST: a read of a query execution that ran on Athena's own SQL engine line
//! reports the reuse behaviour the query RAN UNDER —
//! `QueryExecution$ResultReuseConfiguration` is "the query result reuse behavior that was used
//! for the query", whose `ResultReuseByAgeConfiguration$Enabled` (required, default false) is
//! "true if previous query results can be reused when the query is run; otherwise, false",
//! beside the `MaxAgeInMinutes` the submission asked for (`@range` 0 to 10080) — and the
//! verdict of the run beside it, `QueryExecutionStatistics$ResultReuseInformation`, whose
//! `ReusedPreviousResult` (required, default false) is "true if a previous query result was
//! reused; false if the result was generated from a new run of the query". Because both
//! members are members of `QueryExecution` and of the statistics it carries, the SINGLE read
//! and the BATCH read report the same structure for the same execution: a batch element is the
//! same projection as the one `GetQueryExecution` answers with, so the two cannot drift.
//!
//! The rows differ along what the rule generalises over — what the submission asked for
//! (nothing at all, reuse turned off, reuse turned on at each published bound of the maximum
//! age and inside it, and an empty reuse configuration) — so what decides the reported policy
//! is seen to be the behaviour in effect for the execution rather than the statement, the
//! workgroup or whether the request carried the structure at all.
//!
//! Every call goes over this service's own wire through the same router the emulator boots.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::QUERY_STATE_SUCCEEDED;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, router, settled, start};

/// Where every query here writes its results; the bucket is one the harness holds for every
/// suite.
const OUTPUT_LOCATION: &str = "s3://athena-results/reuse-members/";

/// One row: a submission and the `ResultReuseByAgeConfiguration` the read must report for it.
struct Row {
    /// What the row is.
    case: &'static str,
    /// The statement it submits — distinct per row, so no row is answered out of another
    /// row's result and every row's verdict is the verdict of its own run.
    sql: &'static str,
    /// The `ResultReuseConfiguration` the submission carries, if any.
    reuse: Option<Value>,
    /// The `ResultReuseByAgeConfiguration` the read must report.
    expected: Value,
}

/// A `ResultReuseConfiguration` asking for reuse inside `max_age` minutes.
fn reuse_within(max_age: i64) -> Value {
    json!({ "ResultReuseByAgeConfiguration": { "Enabled": true, "MaxAgeInMinutes": max_age } })
}

/// The rows under test.
///
/// The maximum ages come from `ResultReuseByAgeConfiguration$MaxAgeInMinutes`, whose `@range`
/// is 0 to 10080
/// (`smithy_query(query="shape",shape="com.amazonaws.athena#ResultReuseByAgeConfiguration")`):
/// both published bounds and one age inside them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a submission that carried no reuse configuration",
            sql: "SELECT CAST(1 AS INTEGER) AS one",
            reuse: None,
            expected: json!({ "Enabled": false }),
        },
        Row {
            case: "a submission that turned reuse off",
            sql: "SELECT CAST(2 AS INTEGER) AS two",
            reuse: Some(json!({ "ResultReuseByAgeConfiguration": { "Enabled": false } })),
            expected: json!({ "Enabled": false }),
        },
        Row {
            case: "a submission that turned reuse on at the lowest age the range admits",
            sql: "SELECT CAST(3 AS INTEGER) AS three",
            reuse: Some(reuse_within(0)),
            expected: json!({ "Enabled": true, "MaxAgeInMinutes": 0 }),
        },
        Row {
            case: "a submission that turned reuse on inside the range",
            sql: "SELECT CAST(4 AS INTEGER) AS four",
            reuse: Some(reuse_within(45)),
            expected: json!({ "Enabled": true, "MaxAgeInMinutes": 45 }),
        },
        Row {
            case: "a submission that turned reuse on at the highest age the range admits",
            sql: "SELECT CAST(5 AS INTEGER) AS five",
            reuse: Some(reuse_within(10_080)),
            expected: json!({ "Enabled": true, "MaxAgeInMinutes": 10_080 }),
        },
        Row {
            case: "a submission that carried an empty reuse configuration",
            sql: "SELECT CAST(6 AS INTEGER) AS six",
            reuse: Some(json!({})),
            expected: json!({ "Enabled": false }),
        },
    ]
}

/// Submit the row's statement, with the reuse its row asks for, and answer with the execution
/// id.
async fn submit(router: &MultiServiceRouter, row: &Row) -> String {
    let mut request = json!({
        "QueryString": row.sql,
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
    });
    if let Some(reuse) = row.reuse.clone() {
        request["ResultReuseConfiguration"] = reuse;
    }
    start(router, &request).await
}

/// The reuse policy and the reuse verdict `execution` reports, asserted against the row.
fn assert_reuse_members(case: &str, where_read: &str, execution: &Value, expected: &Value) {
    assert_eq!(
        &execution["ResultReuseConfiguration"]["ResultReuseByAgeConfiguration"],
        expected,
        "case {case:?} read through {where_read}: expected the reuse behaviour {expected}, \
         got {execution}"
    );
    assert_eq!(
        execution["Statistics"]["ResultReuseInformation"],
        json!({ "ReusedPreviousResult": false }),
        "case {case:?} read through {where_read}: every row runs its own statement, so no \
         previous result answered it, got {execution}"
    );
}

/// RULE: both read paths report the reuse behaviour the execution ran under and the verdict of
/// its run, and report the SAME `QueryExecution` for the same execution.
#[tokio::test]
async fn every_read_path_reports_the_reuse_behaviour_the_execution_ran_under() {
    let router = router();
    let rows = rows();

    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        started.push((row, submit(&router, row).await));
    }

    // The single read, one execution at a time: the policy in effect and the verdict of the
    // run are reported for every row, whatever its submission carried.
    let mut single: Vec<(&Row, String, Value)> = Vec::new();
    for (row, id) in &started {
        let execution = settled(&router, id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {:?}: the query must succeed before its members are read, got {execution}",
            row.case
        );
        assert_reuse_members(row.case, "GetQueryExecution", &execution, &row.expected);
        single.push((row, id.clone(), execution));
    }

    // The batch read, every execution at once: each element is the same projection, so it
    // carries the same two structures — and the same execution as a whole.
    let ids: Vec<&str> = single.iter().map(|(_, id, _)| id.as_str()).collect();
    let (status, body) = call(
        &router,
        "BatchGetQueryExecution",
        &json!({ "QueryExecutionIds": ids }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the batch read must answer 200, got {status} with {body}"
    );
    let batch = body["QueryExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        batch.len(),
        single.len(),
        "the batch read must report every execution it was given, got {body}"
    );

    for (element, (row, id, execution)) in batch.iter().zip(&single) {
        assert_eq!(
            element["QueryExecutionId"].as_str(),
            Some(id.as_str()),
            "case {:?}: the batch reports its executions in the order it was given them, \
             got {element}",
            row.case
        );
        assert_reuse_members(row.case, "BatchGetQueryExecution", element, &row.expected);
        assert_eq!(
            element, execution,
            "case {:?}: the batch element is the same projection the single read answers \
             with, got {element} against {execution}",
            row.case
        );
    }
}
