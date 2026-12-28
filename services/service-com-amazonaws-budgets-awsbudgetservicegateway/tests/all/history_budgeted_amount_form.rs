// SPDX-License-Identifier: CC0-1.0

//! The FORM a performance-history record states its BUDGETED figure in, over the spellings
//! one value can be written in, over the write that set the limit, and over the period
//! series the record belongs to.
//!
//! RULE: `BudgetedAndActualAmounts$BudgetedAmount` reports the VALUE the budget's limit for
//! that period names, in the shortest exact decimal naming that value — insignificant zeros
//! dropped on both sides and NO fractional part written where the value has none — whatever
//! spelling the limit was written in, whichever write (`CreateBudget` or `UpdateBudget`) set
//! it, and whatever time unit the period belongs to. `Spend$Amount` targets `NumericValue`,
//! a STRING whose `@pattern ^([0-9]*\.)?[0-9]+$`
//! (`smithy_query(query="shape",shape="com.amazonaws.budgets#NumericValue")`) admits many
//! spellings of one value, so the member carries no numeric type to format: the recorded
//! answers state a limit written `250` as `250` in that budget's history, while the budget's
//! own read states the same value with a fractional part (`25` reads back as `25.0`), which
//! is the one distinction these tables hold the two reads to.
//!
//! The tables span the class the recorded call is one row of: their rows differ along where a
//! spelling's insignificant zeros sit, how many digits it carries, whether the value has a
//! fractional part at all, and the `TimeUnit` whose period series the record belongs to.
//!
//! The harness (`router`, `call`, `caller_account`) is `tests/all/budget_lifecycle.rs`' and
//! the history helpers are `tests/all/budget_performance_history.rs`' own, so every suite in
//! this target drives the service the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::budget_lifecycle::{call, caller_account, router};
use super::budget_performance_history::{ask, create, history, records};
use super::budget_read_projection::month_start_offset;

/// The unit of measurement every budget below is created with — one unit for the limit and
/// the spend measured against it (`Spend$Unit`: "the unit of measurement that's used for the
/// budget forecast, actual spend, or budget threshold").
const UNIT: &str = "USD";

/// One row of the spelling table: a `Spend$Amount` as a request WRITES it, the decimal the
/// budget's own read states that value in, and the decimal a performance-history record
/// states it in.
///
/// Every spelling is one the `NumericValue` `@pattern` admits, and all three columns are
/// written out rather than derived from one another, so no row can agree with a wrong
/// implementation by construction.
const SPELLINGS: &[(&str, &str, &str)] = &[
    // An integral value: the history writes no fractional part, the budget's own read does.
    // This is the class the recorded answer is one case of.
    ("250", "250.0", "250"),
    ("250.0", "250.0", "250"),
    ("250.00", "250.0", "250"),
    ("0", "0.0", "0"),
    // Insignificant zeros before the digits that matter, after them, and on both sides.
    ("007", "7.0", "7"),
    ("0.50", "0.5", "0.5"),
    ("0300.50", "300.5", "300.5"),
    ("000.000", "0.0", "0"),
    // No integer part written at all: the value still has one.
    (".5", "0.5", "0.5"),
    // More significant digits than a binary floating-point number holds, so a value
    // re-rendered through one would come back with different digits.
    (
        "12345678901234567890.12345678901234567891",
        "12345678901234567890.12345678901234567891",
        "12345678901234567890.12345678901234567891",
    ),
];

/// The limit every budget of the first table is CREATED with: a spelling of its own, naming a
/// value no row of [`SPELLINGS`] names — so a record that reports the created limit after an
/// update replaced it is caught rather than passing.
const CREATED_WRITTEN: &str = "0011.2500";

/// [`CREATED_WRITTEN`] as a history record states it.
const CREATED_IN_HISTORY: &str = "11.25";

/// The spelling the time-unit table writes its limit in: insignificant zeros on both sides of
/// an integral value, so the form a record reports cannot be the spelling carried through.
const ACROSS_UNITS_WRITTEN: &str = "0250.000";

/// [`ACROSS_UNITS_WRITTEN`] as the budget's own read states it.
const ACROSS_UNITS_IN_READ: &str = "250.0";

/// [`ACROSS_UNITS_WRITTEN`] as a history record states it.
const ACROSS_UNITS_IN_HISTORY: &str = "250";

/// Every `TimeUnit` a budget with a performance history can be created with: the catalog
/// `smithy_query(query="shape",shape="com.amazonaws.budgets#TimeUnit")` lists, less
/// `ANNUALLY` — "Budget history isn't available for ANNUAL budgets"
/// (`DescribeBudgetPerformanceHistory`), which its own suite asserts is refused.
const HISTORIED_TIME_UNITS: [&str; 5] = ["DAILY", "WEEKLY", "MONTHLY", "QUARTERLY", "CUSTOM"];

/// A cost budget whose limit is `written`, covering the two months before the one in
/// progress as well as that one — so its history has a record per period of its series
/// rather than a single one.
fn cost_budget(name: &str, time_unit: &str, written: &str) -> Value {
    json!({
        "BudgetName": name,
        "BudgetType": "COST",
        "TimeUnit": time_unit,
        "BudgetLimit": {"Amount": written, "Unit": UNIT},
        "TimePeriod": {"Start": month_start_offset(-2)},
    })
}

/// The `BudgetedAmount` of every record `name`'s history reports, failing the test if the
/// read was refused or reported no period at all (a rule about what a record carries would
/// pass vacuously over an empty history).
async fn budgeted_amounts(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let (status, body) = history(router, &ask(name)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBudgetPerformanceHistory to answer 200, got {status} \
         {body}"
    );
    let reported = records(&body);
    assert!(
        !reported.is_empty(),
        "case {case:?}: expected the periods the budget has run for, got {body}"
    );
    reported
        .iter()
        .map(|record| record["BudgetedAmount"].clone())
        .collect()
}

/// The `BudgetLimit` the budget's own read reports for `name`.
async fn reported_limit(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, body) = call(
        router,
        "DescribeBudget",
        &json!({"AccountId": caller_account(), "BudgetName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBudget to answer 200, got {status} {body}"
    );
    body["Budget"]["BudgetLimit"].clone()
}

/// RULE: a history record states the limit in force for its period as the shortest exact
/// decimal naming that limit's value, with no fractional part where the value has none —
/// whatever spelling the limit was written in and whichever write set it — while the budget's
/// own read states that same value WITH a fractional part.
#[tokio::test]
async fn a_history_states_the_limit_each_write_set_in_its_own_decimal_form() {
    for (written, in_read, in_history) in SPELLINGS {
        // One store per row, so rows cannot see each other's budgets: every request names
        // the one account this service serves.
        let router = router();
        let name = "history-amount-form";
        create(
            &router,
            written,
            &cost_budget(name, "MONTHLY", CREATED_WRITTEN),
        )
        .await;

        // The limit the budget was CREATED with, as its history states it. The update below
        // replaces it, so a record that still reports this value afterwards is one that did
        // not follow the write.
        for amount in budgeted_amounts(&router, written, name).await {
            assert_eq!(
                amount,
                json!({"Amount": CREATED_IN_HISTORY, "Unit": UNIT}),
                "case {written:?}: expected the created limit {CREATED_IN_HISTORY:?} before \
                 the update, got {amount}"
            );
        }

        let (status, body) = call(
            &router,
            "UpdateBudget",
            &json!({
                "AccountId": caller_account(),
                "NewBudget": cost_budget(name, "MONTHLY", written),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {written:?}: expected UpdateBudget to answer 200, got {status} {body}"
        );

        let limit = reported_limit(&router, written, name).await;
        assert_eq!(
            limit,
            json!({"Amount": in_read, "Unit": UNIT}),
            "case {written:?}: expected the budget's own read to state the limit as \
             {in_read:?}, got {limit}"
        );

        for amount in budgeted_amounts(&router, written, name).await {
            assert_eq!(
                amount,
                json!({"Amount": in_history, "Unit": UNIT}),
                "case {written:?}: expected the budgeted amount {in_history:?}, got {amount}"
            );
        }
    }
}

/// RULE: the form follows from the VALUE, not from the period series the record belongs to —
/// one spelling of one value reads back the same way in every record of every time unit whose
/// budget has a history.
#[tokio::test]
async fn every_time_units_records_state_one_value_the_same_way() {
    for time_unit in HISTORIED_TIME_UNITS {
        let router = router();
        let name = "history-amount-form-by-unit";
        create(
            &router,
            time_unit,
            &cost_budget(name, time_unit, ACROSS_UNITS_WRITTEN),
        )
        .await;

        let limit = reported_limit(&router, time_unit, name).await;
        assert_eq!(
            limit,
            json!({"Amount": ACROSS_UNITS_IN_READ, "Unit": UNIT}),
            "case {time_unit:?}: expected the budget's own read to state the limit as \
             {ACROSS_UNITS_IN_READ:?}, got {limit}"
        );

        for amount in budgeted_amounts(&router, time_unit, name).await {
            assert_eq!(
                amount,
                json!({"Amount": ACROSS_UNITS_IN_HISTORY, "Unit": UNIT}),
                "case {time_unit:?}: expected the budgeted amount \
                 {ACROSS_UNITS_IN_HISTORY:?}, got {amount}"
            );
        }
    }
}
