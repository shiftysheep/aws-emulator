// SPDX-License-Identifier: CC0-1.0

//! The FORM the values a read reports take, and the members a read always reports.
//!
//! Three rules, each asserted over a table whose rows differ along what the rule
//! generalises over:
//!
//! 1. Every timestamp this service reports is epoch seconds at no finer resolution than a
//!    MILLISECOND, and every bound of a budget's time period is a whole second.
//!    `GenericTimestamp` is what every timestamp member of this model targets
//!    (`smithy_query(query="shape",shape="GenericTimestamp,TimePeriod,HealthStatus")`) and the
//!    awsJson protocol renders it as epoch seconds. A `TimePeriod` bound is a calendar instant
//!    the caller stated or the documented default for the budget's time unit, so it names a
//!    whole second; an instant the SERVICE stamps is its record of when it wrote, so it is the
//!    clock's own reading to the millisecond, which is what lets two writes of one budget be
//!    told apart (`tests/all/budget_write_stamp_ordering.rs`).
//! 2. A budget's `BudgetLimitDimensions` is reported as the LIST it is — "if you don't set
//!    `BudgetLimitDimensions`, the limit applies to the total spend of the budget"
//!    (`Budget$BudgetLimitDimensions`), so a budget that carries no dimension has an EMPTY
//!    set of them, which is what the recorded answers report for such a budget.
//! 3. The `FilterExpression` a budget was created with is part of the budget every read
//!    reports: the recorded `DescribeBudget` answer carries the expression the budget was
//!    created with on a read that did not ask for it with `ShowFilterExpression`.
//!
//! The harness (`router`, `call`, `caller_account`, `same`) is the one
//! `tests/all/budget_lifecycle.rs` builds, and the action builders are
//! `tests/all/budget_action_execution.rs`' own, so every suite in this target drives the
//! service the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::budget_action_execution::seed_action;
use super::budget_lifecycle::{call, caller_account, router, same};

/// Every member name of this service's model that carries a timestamp: the members
/// targeting `GenericTimestamp` on the shapes the reads below report — the budget itself
/// (`LastUpdatedTime`, the overlay's `CreatedAt`), its `TimePeriod` (`Start`, `End`), its
/// `HealthStatus` and `SpendSummary` (`LastUpdatedTime`), its `AutoAdjustData`
/// (`LastAutoAdjustTime`), the rows of its spend (`LastUsageTime`, `LastUpdatedTime`) and
/// the records of a budget action's history (`Timestamp`).
///
/// Written out from the model rather than matched by shape, so a member a read reports
/// under one of these names is held to the rule wherever it appears in the answer.
const TIMESTAMP_MEMBERS: [&str; 7] = [
    "CreatedAt",
    "LastUpdatedTime",
    "Start",
    "End",
    "LastUsageTime",
    "LastAutoAdjustTime",
    "Timestamp",
];

/// Every `(path, value)` pair in `body` whose member name is one of [`TIMESTAMP_MEMBERS`],
/// at any depth — so a timestamp nested inside a budget, a summary, a row or a history
/// record is found wherever the answer carries it.
fn timestamps(body: &Value, path: &str, found: &mut Vec<(String, Value)>) {
    match body {
        Value::Object(members) => {
            for (member, value) in members {
                let here = format!("{path}.{member}");
                if TIMESTAMP_MEMBERS.contains(&member.as_str()) {
                    found.push((here.clone(), value.clone()));
                }
                timestamps(value, &here, found);
            }
        }
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                timestamps(entry, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// One row of the budget table: the `Budget` to create, and whether it attributes its spend
/// to a kind of principal (which is what gives the per-principal read a budget to report).
struct Row {
    case: &'static str,
    budget: Value,
}

/// The budget table. Rows differ along the members that carry a timestamp or a dimension:
/// whether the budget names its own `TimePeriod`, whether it carries a
/// `BudgetLimitDimensions` (and so the `SpendAttributions` that dimension must be keyed
/// by), whether its metric makes it user-based (and so whether a `SpendSummary` is
/// reported at all), whether its amount comes from a fixed limit, a planned map or
/// `AutoAdjustData`, and the granularity of its periods.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a monthly cost budget with one limit for the whole budget",
            budget: json!({
                "BudgetName": "forms-plain",
                "TimeUnit": "MONTHLY",
                "BudgetType": "COST",
                "BudgetLimit": {"Amount": "25", "Unit": "USD"}
            }),
        },
        Row {
            case: "a user-based budget attributed per principal, with no dimension",
            budget: json!({
                "BudgetName": "forms-attributed",
                "TimeUnit": "MONTHLY",
                "BudgetType": "COST",
                "BudgetLimit": {"Amount": "25", "Unit": "USD"},
                "SpendAttributions": ["IAM_PRINCIPAL"],
                "Metrics": ["PublicOnDemandCost"],
                "FilterExpression": {
                    "And": [
                        {"Dimensions": {"Key": "USAGE_TYPE_GROUP", "Values": ["Bedrock"]}},
                        {"Dimensions": {"Key": "REGION", "Values": ["us-west-2"]}}
                    ]
                }
            }),
        },
        Row {
            case: "a user-based budget with a limit for each Identity Center user",
            budget: json!({
                "BudgetName": "forms-dimensioned",
                "TimeUnit": "DAILY",
                "BudgetType": "COST",
                "BudgetLimit": {"Amount": "7.5", "Unit": "USD"},
                "SpendAttributions": ["IDENTITY_CENTER_USER"],
                "BudgetLimitDimensions": [{"Type": "DIMENSION", "Key": "IDENTITY_CENTER_USER"}],
                "Metrics": ["EstimatedContractedCost"],
                "TimePeriod": {"Start": 1_704_067_200_i64}
            }),
        },
        Row {
            case: "a quarterly planned-limit budget",
            budget: json!({
                "BudgetName": "forms-planned",
                "TimeUnit": "QUARTERLY",
                "BudgetType": "COST",
                "PlannedBudgetLimits": {
                    "1704067200": {"Amount": "10", "Unit": "USD"}
                }
            }),
        },
        Row {
            case: "an auto-adjusting usage budget",
            budget: json!({
                "BudgetName": "forms-auto-adjust",
                "TimeUnit": "WEEKLY",
                "BudgetType": "USAGE",
                "AutoAdjustData": {
                    "AutoAdjustType": "HISTORICAL",
                    "HistoricalOptions": {"BudgetAdjustmentPeriod": 1}
                }
            }),
        },
    ]
}

/// The name of the budget a row creates.
fn budget_name(row: &Row) -> String {
    row.budget["BudgetName"]
        .as_str()
        .expect("every row names its budget")
        .to_string()
}

/// Create `row`'s budget, failing the test if the setup call did not take.
async fn create(router: &MultiServiceRouter, account_id: &str, row: &Row) {
    let (status, body) = call(
        router,
        "CreateBudget",
        &json!({"AccountId": account_id, "Budget": row.budget.clone()}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected CreateBudget to answer 200, got {status} {body}",
        row.case
    );
}

/// Every read of one budget this service serves, as `(operation, request)`.
fn reads(account_id: &str, name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "DescribeBudget",
            json!({"AccountId": account_id, "BudgetName": name}),
        ),
        ("DescribeBudgets", json!({"AccountId": account_id})),
        (
            "DescribeBudgetSpend",
            json!({"AccountId": account_id, "BudgetName": name}),
        ),
        (
            "DescribeBudgetSpendForPrincipal",
            json!({
                "AccountId": account_id,
                "Principal": {
                    "Type": "IAM_PRINCIPAL",
                    "Id": format!("arn:aws:iam::{account_id}:role/app-runtime")
                }
            }),
        ),
        (
            "DescribeBudgetPerformanceHistory",
            json!({"AccountId": account_id, "BudgetName": name}),
        ),
    ]
}

/// The timestamp members whose value is a bound of a budget's TIME PERIOD rather than an
/// instant this service stamped: a calendar instant, so a whole number of seconds.
const PERIOD_BOUND_MEMBERS: [&str; 2] = ["Start", "End"];

/// How many decimal digits of epoch seconds a reported timestamp may carry: a millisecond,
/// the finest resolution this service's stamps are read at.
const MAX_FRACTION_DIGITS: usize = 3;

/// RULE 1: every timestamp a read of this service reports is epoch seconds at no finer
/// resolution than a millisecond, and every bound of a budget's time period is a whole
/// second — on every read of a budget, of its spend, of its performance history and of a
/// budget action's history.
#[tokio::test]
async fn every_timestamp_a_read_reports_is_a_whole_number_of_epoch_seconds() {
    for row in rows() {
        // One store per row, so rows cannot see each other's budgets: every request names
        // the one account this service serves.
        let router = router();
        let account_id = caller_account();
        create(&router, &account_id, &row).await;
        let name = budget_name(&row);

        let mut operations = reads(&account_id, &name);
        // A budget action's history records the instant of each event it holds, which is
        // the other instant this service stamps.
        let action_id = seed_action(&router, &account_id, &name).await;
        operations.push((
            "DescribeBudgetActionHistories",
            json!({"AccountId": &account_id, "BudgetName": &name, "ActionId": &action_id}),
        ));

        let mut seen_any = false;
        for (operation, request) in operations {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 200,
                "case {:?} {operation}: expected 200, got {status} {body}",
                row.case
            );
            let mut found = Vec::new();
            timestamps(&body, "$", &mut found);
            seen_any |= !found.is_empty();
            for (path, value) in found {
                let seconds = value.as_f64().unwrap_or_else(|| {
                    panic!(
                        "case {:?} {operation}: expected {path} to be an epoch number, got \
                         {value}",
                        row.case
                    )
                });
                let member = path.rsplit('.').next().unwrap_or(path.as_str());
                if PERIOD_BOUND_MEMBERS.contains(&member) {
                    assert!(
                        seconds.fract() == 0.0,
                        "case {:?} {operation}: expected {path} in whole epoch seconds, got \
                         {seconds}",
                        row.case
                    );
                    continue;
                }
                // Read off the rendered number rather than the float, so the assertion is
                // about the digits the answer carries.
                let rendered = value.to_string();
                let digits = rendered
                    .split_once('.')
                    .map_or(0, |(_whole, fraction)| fraction.len());
                assert!(
                    digits <= MAX_FRACTION_DIGITS,
                    "case {:?} {operation}: expected {path} in epoch seconds to no finer than \
                     a millisecond, got {rendered}",
                    row.case
                );
            }
        }
        // The rule is about the timestamps an answer carries, so a row that found none
        // would pass it vacuously.
        assert!(
            seen_any,
            "case {:?}: expected the reads of the budget to carry a timestamp",
            row.case
        );
    }
}

/// RULE 2: every read of a budget reports its `BudgetLimitDimensions` as the list of
/// dimensions its limit applies to separately — the empty list for a budget that sets none.
#[tokio::test]
async fn a_budget_read_reports_its_limit_dimensions_as_a_list() {
    for row in rows() {
        let router = router();
        let account_id = caller_account();
        create(&router, &account_id, &row).await;
        let name = budget_name(&row);
        let expected = row
            .budget
            .get("BudgetLimitDimensions")
            .cloned()
            .unwrap_or_else(|| json!([]));

        for (operation, reported) in [
            (
                "DescribeBudget",
                call(
                    &router,
                    "DescribeBudget",
                    &json!({"AccountId": &account_id, "BudgetName": &name}),
                )
                .await
                .1["Budget"]
                    .clone(),
            ),
            (
                "DescribeBudgets",
                call(
                    &router,
                    "DescribeBudgets",
                    &json!({"AccountId": &account_id}),
                )
                .await
                .1["Budgets"][0]
                    .clone(),
            ),
        ] {
            assert!(
                same(&reported["BudgetLimitDimensions"], &expected),
                "case {:?} {operation}: expected the dimensions {expected}, got {}",
                row.case,
                reported["BudgetLimitDimensions"]
            );
        }
    }
}

/// RULE 3: the `FilterExpression` a budget was created with is reported by every read of
/// it, whatever `ShowFilterExpression` says — and a budget created with none reports none.
#[tokio::test]
async fn a_budgets_filter_expression_is_reported_by_every_read_of_it() {
    for row in rows() {
        let router = router();
        let account_id = caller_account();
        create(&router, &account_id, &row).await;
        let name = budget_name(&row);
        let expected = row.budget.get("FilterExpression").cloned();

        for show in [None, Some(false), Some(true)] {
            let mut single = json!({"AccountId": &account_id, "BudgetName": &name});
            let mut listing = json!({"AccountId": &account_id});
            if let Some(flag) = show {
                single["ShowFilterExpression"] = json!(flag);
                listing["ShowFilterExpression"] = json!(flag);
            }
            let reported = [
                (
                    "DescribeBudget",
                    call(&router, "DescribeBudget", &single).await.1["Budget"].clone(),
                ),
                (
                    "DescribeBudgets",
                    call(&router, "DescribeBudgets", &listing).await.1["Budgets"][0].clone(),
                ),
            ];
            for (operation, budget) in reported {
                match &expected {
                    Some(expression) => assert!(
                        same(
                            &budget
                                .get("FilterExpression")
                                .cloned()
                                .unwrap_or(Value::Null),
                            expression
                        ),
                        "case {:?} {operation} show={show:?}: expected the stored \
                         FilterExpression {expression}, got {budget}",
                        row.case
                    ),
                    None => assert!(
                        budget.get("FilterExpression").is_none(),
                        "case {:?} {operation} show={show:?}: a budget created with no \
                         FilterExpression must report none, got {budget}",
                        row.case
                    ),
                }
            }
        }
    }
}
