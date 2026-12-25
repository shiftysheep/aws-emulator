// SPDX-License-Identifier: CC0-1.0

//! The instant a WRITE leaves on a budget, and the order two writes of one budget report.
//!
//! RULE: `LastUpdatedTime` is "the last time that you updated this budget"
//! (`smithy_query(query="shape",shape="Budget")`), so the instant a write stamps on a budget
//! is the instant of THAT write: every later write of the same budget reports an instant
//! strictly past the one the write before it left, however quickly the two calls followed
//! each other, and every read between two writes reports the instant the last write left.
//!
//! The rows differ along what the rule generalises over: the budget's time unit and type,
//! whether the update changes the budget's limit or re-sends what it already carried, and how
//! many successive writes the budget takes — the recorded case is one update of one budget.
//!
//! The harness (`router`, `call`, `caller_account`, `limit_amount_for`) is the one
//! `tests/all/budget_lifecycle.rs` builds, so every suite in this target drives the service
//! the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::budget_lifecycle::{call, caller_account, limit_amount_for, router};

/// One row: a case name, the budget's time unit and type, how many updates follow the
/// create, and whether each update changes the limit the budget carries.
struct Row {
    case: &'static str,
    time_unit: &'static str,
    budget_type: &'static str,
    updates: usize,
    changes_the_limit: bool,
}

/// The table. The time unit and the budget type come from the model's own catalogs
/// (`smithy_query(query="shape",shape="TimeUnit,BudgetType")`, generated into
/// `src/ops/types/shared_types.rs`); the amount a utilization or coverage budget may carry is
/// the documented one (`limit_amount_for`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a monthly cost budget whose limit the update raises",
            time_unit: "MONTHLY",
            budget_type: "COST",
            updates: 1,
            changes_the_limit: true,
        },
        Row {
            case: "a daily usage budget updated with the budget it already carries",
            time_unit: "DAILY",
            budget_type: "USAGE",
            updates: 1,
            changes_the_limit: false,
        },
        Row {
            case: "an annual cost budget written three times in a row",
            time_unit: "ANNUALLY",
            budget_type: "COST",
            updates: 3,
            changes_the_limit: true,
        },
        Row {
            case: "a quarterly RI utilization budget, whose limit is the documented one",
            time_unit: "QUARTERLY",
            budget_type: "RI_UTILIZATION",
            updates: 2,
            changes_the_limit: false,
        },
    ]
}

/// The budget `row` names, carrying `amount` as its limit.
fn budget(row: &Row, name: &str, amount: &str) -> Value {
    json!({
        "BudgetName": name,
        "BudgetType": row.budget_type,
        "TimeUnit": row.time_unit,
        "BudgetLimit": {
            "Amount": limit_amount_for(row.budget_type, amount),
            "Unit": if row.budget_type == "USAGE" { "GB" } else { "USD" },
        },
    })
}

/// The `LastUpdatedTime` a read reports, in epoch seconds — a number, since the awsJson
/// protocol renders every timestamp of this service as epoch seconds.
fn last_updated(case: &str, body: &Value) -> f64 {
    body["Budget"]["LastUpdatedTime"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a LastUpdatedTime, got {body}"))
}

/// Read the budget back and report the instant its last write left.
async fn read_stamp(router: &MultiServiceRouter, account_id: &str, name: &str, case: &str) -> f64 {
    let (status, body) = call(
        router,
        "DescribeBudget",
        &json!({"AccountId": account_id, "BudgetName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBudget to answer 200, got {status} {body}"
    );
    last_updated(case, &body)
}

/// RULE: every write of a budget stamps `LastUpdatedTime` with the instant of that write, so
/// each successive write reports an instant strictly past the one before it and every read in
/// between reports the stamp the last write left.
#[tokio::test]
async fn each_write_of_a_budget_stamps_an_instant_past_the_write_before_it() {
    for row in rows() {
        // One store per row, so rows cannot see each other's budgets.
        let router = router();
        let account_id = caller_account();
        let name = format!("stamp-{}-{}", row.time_unit, row.budget_type).to_ascii_lowercase();

        let (status, body) = call(
            &router,
            "CreateBudget",
            &json!({"AccountId": &account_id, "Budget": budget(&row, &name, "100.0")}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected CreateBudget to answer 200, got {status} {body}",
            row.case
        );

        let mut previous = read_stamp(&router, &account_id, &name, row.case).await;
        let created = previous;
        for write in 1..=row.updates {
            let amount = if row.changes_the_limit {
                format!("{}.0", 100 + write * 10)
            } else {
                "100.0".to_string()
            };
            let (status, body) = call(
                &router,
                "UpdateBudget",
                &json!({
                    "AccountId": &account_id,
                    "NewBudget": budget(&row, &name, &amount),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?} write {write}: expected UpdateBudget to answer 200, got {status} \
                 {body}",
                row.case
            );
            let stamped = read_stamp(&router, &account_id, &name, row.case).await;
            assert!(
                stamped > previous,
                "case {:?} write {write}: expected LastUpdatedTime past {previous}, got {stamped}",
                row.case
            );
            // Nothing wrote the budget since, so every further read reports that same stamp.
            let again = read_stamp(&router, &account_id, &name, row.case).await;
            assert!(
                (again - stamped).abs() < f64::EPSILON,
                "case {:?} write {write}: expected a read to report the stored stamp {stamped}, \
                 got {again}",
                row.case
            );
            previous = stamped;
        }
        assert!(
            previous > created,
            "case {:?}: expected the writes to carry LastUpdatedTime past the create's {created}, \
             got {previous}",
            row.case
        );
    }
}
