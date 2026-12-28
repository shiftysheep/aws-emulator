// SPDX-License-Identifier: CC0-1.0

//! The instant a write leaves on a budget, as every read that reports it sees it.
//!
//! RULE: a write of a budget records ONE instant — "the last time that you updated this
//! budget" (`Budget$LastUpdatedTime`, `smithy_query(query="shape",shape="Budget")`) — and
//! every read that reports when the budget was last written reports exactly that stored
//! instant, while every later write of the same budget records an instant strictly past the
//! one the write before it left, however quickly the two calls followed each other. The reads
//! that report it are the budget's own (`DescribeBudget`), the account-wide listing
//! (`DescribeBudgets`), the summary of its spend (`SpendSummary$LastUpdatedTime`, "the time
//! when Amazon Web Services Budgets last updated the spend for the current period", carried
//! only by a user-based budget) and the spend read itself
//! (`DescribeBudgetSpendResponse$LastUpdatedTime`, the same sentence).
//!
//! `tests/all/budget_write_stamp_ordering.rs` asserts the ORDER two writes report through the
//! budget's own read; this suite asserts that the instant each write records is the single
//! stored value all four surfaces agree on, so no surface can recompute it from the clock of
//! the read instead of reporting the write's.
//!
//! The rows differ along what the rule generalises over: the budget's time unit and type,
//! whether it attributes spend per principal (so whether it is read with a `SpendSummary` at
//! all), and how many successive writes it takes.
//!
//! The harness (`router`, `call`, `caller_account`, `limit_amount_for`, `same`) is the one
//! `tests/all/budget_lifecycle.rs` builds, so every suite in this target drives the service
//! the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The model-derived catalogs and the service's own published list of the metrics that make a
/// budget user-based, so the table cannot drift from the model or from the code under test.
use service_com_amazonaws_budgets_awsbudgetservicegateway::ops::types::{
    BUDGET_LIMIT_DIMENSION_TYPE_VALUES, SPEND_ATTRIBUTION_VALUES,
};
use service_com_amazonaws_budgets_awsbudgetservicegateway::state::USER_BASED_METRICS;

use super::budget_lifecycle::{call, caller_account, limit_amount_for, router, same};

/// One row: a case name, the budget's time unit and type, whether it attributes its spend per
/// principal (which is what gives it a `SpendSummary`), and how many updates follow the create.
struct Row {
    case: &'static str,
    time_unit: &'static str,
    budget_type: &'static str,
    per_principal: bool,
    updates: usize,
}

/// The table. Time units and budget types come from the model's own catalogs
/// (`smithy_query(query="shape",shape="TimeUnit,BudgetType")`, generated into
/// `src/ops/types/shared_types.rs`); the amount a utilization or coverage budget may carry is
/// the documented one (`limit_amount_for`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a monthly cost budget that attributes spend per principal",
            time_unit: "MONTHLY",
            budget_type: "COST",
            per_principal: true,
            updates: 2,
        },
        Row {
            case: "a daily usage budget that attributes spend to nobody",
            time_unit: "DAILY",
            budget_type: "USAGE",
            per_principal: false,
            updates: 3,
        },
        Row {
            case: "a quarterly savings-plans coverage budget, limited to the documented amount",
            time_unit: "QUARTERLY",
            budget_type: "SAVINGS_PLANS_COVERAGE",
            per_principal: false,
            updates: 1,
        },
        Row {
            case: "an annual cost budget per principal, written three times over",
            time_unit: "ANNUALLY",
            budget_type: "COST",
            per_principal: true,
            updates: 3,
        },
    ]
}

/// The budget `row` names, carrying `amount` as its limit.
///
/// A budget that attributes spend per principal names the kind of principal it attributes to
/// (`Budget$SpendAttributions`) and limits each of them separately under a dimension keyed by
/// that same value — "the dimension key must be the same value as the budget's
/// `SpendAttributions`" (`Budget$BudgetLimitDimensions`) — and is aggregated by one of the two
/// metrics that make a budget user-based (`USER_BASED_METRICS`).
fn budget(row: &Row, name: &str, amount: &str) -> Value {
    let mut budget = json!({
        "BudgetName": name,
        "BudgetType": row.budget_type,
        "TimeUnit": row.time_unit,
        "BudgetLimit": {
            "Amount": limit_amount_for(row.budget_type, amount),
            "Unit": if row.budget_type == "USAGE" { "GB" } else { "USD" },
        },
    });
    if row.per_principal {
        let key = SPEND_ATTRIBUTION_VALUES[0];
        budget["Metrics"] = json!([USER_BASED_METRICS[0]]);
        budget["SpendAttributions"] = json!([key]);
        budget["BudgetLimitDimensions"] =
            json!([{"Type": BUDGET_LIMIT_DIMENSION_TYPE_VALUES[0], "Key": key}]);
    }
    budget
}

/// The budget as `DescribeBudget` reports it.
async fn describe(router: &MultiServiceRouter, account_id: &str, name: &str, case: &str) -> Value {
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
    body["Budget"].clone()
}

/// The same budget as the account-wide listing reports it.
async fn listed(router: &MultiServiceRouter, account_id: &str, name: &str, case: &str) -> Value {
    let (status, body) = call(router, "DescribeBudgets", &json!({"AccountId": account_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBudgets to answer 200, got {status} {body}"
    );
    body["Budgets"]
        .as_array()
        .and_then(|budgets| {
            budgets
                .iter()
                .find(|listed| listed["BudgetName"] == json!(name))
        })
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the listing to carry {name:?}, got {body}")
        })
}

/// The spend read of the same budget.
async fn spend(router: &MultiServiceRouter, account_id: &str, name: &str, case: &str) -> Value {
    let (status, body) = call(
        router,
        "DescribeBudgetSpend",
        &json!({"AccountId": account_id, "BudgetName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBudgetSpend to answer 200, got {status} {body}"
    );
    body
}

/// The instant `reported` carries, as the epoch seconds the awsJson protocol renders every
/// timestamp of this service in.
fn seconds(case: &str, surface: &str, reported: &Value) -> f64 {
    reported.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {surface} to report an instant, got {reported}")
    })
}

/// RULE: each write of a budget records one instant, strictly past the instant the write
/// before it recorded, and every read that reports when the budget was last written reports
/// that one stored instant.
#[tokio::test]
async fn every_read_of_a_budget_reports_the_one_instant_its_last_write_recorded() {
    for (index, row) in rows().into_iter().enumerate() {
        // One store per row, so rows cannot see each other's budgets.
        let router = router();
        let account_id = caller_account();
        let name = format!("stamp-surface-{index}");
        let case = row.case;

        let (status, body) = call(
            &router,
            "CreateBudget",
            &json!({"AccountId": &account_id, "Budget": budget(&row, &name, "100.0")}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateBudget to answer 200, got {status} {body}"
        );

        let mut previous: Option<f64> = None;
        let mut created_at: Option<Value> = None;
        for write in 0..=row.updates {
            if write > 0 {
                let amount = format!("{}.0", 100 + write * 10);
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
                    "case {case:?} write {write}: expected UpdateBudget to answer 200, got \
                     {status} {body}"
                );
            }

            let read = describe(&router, &account_id, &name, case).await;
            let stamped = read["LastUpdatedTime"].clone();
            let instant = seconds(case, "DescribeBudget", &stamped);

            // Every other surface reports the SAME stored instant, not a reading of its own.
            let in_list = listed(&router, &account_id, &name, case).await;
            assert!(
                same(&in_list["LastUpdatedTime"], &stamped),
                "case {case:?} write {write}: expected the listing to report the stored \
                 {stamped}, got {}",
                in_list["LastUpdatedTime"]
            );
            let spent = spend(&router, &account_id, &name, case).await;
            assert!(
                same(&spent["LastUpdatedTime"], &stamped),
                "case {case:?} write {write}: expected the spend read to date its figures \
                 {stamped}, got {}",
                spent["LastUpdatedTime"]
            );
            if row.per_principal {
                // A user-based budget is read with the summary of its spend, dated by the
                // instant the budget those figures are measured from was last written.
                assert!(
                    same(&read["SpendSummary"]["LastUpdatedTime"], &stamped),
                    "case {case:?} write {write}: expected the summary to be dated {stamped}, \
                     got {}",
                    read["SpendSummary"]
                );
            } else {
                assert!(
                    read.get("SpendSummary").is_none(),
                    "case {case:?} write {write}: expected no summary on a budget that \
                     attributes spend to nobody, got {}",
                    read["SpendSummary"]
                );
            }

            // The write before this one left an instant strictly earlier: two writes of one
            // budget are two instants, whichever of them the host's clock read as one second.
            if let Some(earlier) = previous {
                assert!(
                    instant > earlier,
                    "case {case:?} write {write}: expected an instant past {earlier}, got \
                     {instant}"
                );
            }
            previous = Some(instant);

            // Editing a budget does not create one, so the instant the create recorded stays
            // exactly where it was while the write instant moves on.
            match &created_at {
                Some(created) => assert!(
                    same(&read["CreatedAt"], created),
                    "case {case:?} write {write}: expected CreatedAt to stay {created}, got {}",
                    read["CreatedAt"]
                ),
                None => {
                    let created = read["CreatedAt"].clone();
                    seconds(case, "DescribeBudget's CreatedAt", &created);
                    created_at = Some(created);
                }
            }
        }
    }
}
