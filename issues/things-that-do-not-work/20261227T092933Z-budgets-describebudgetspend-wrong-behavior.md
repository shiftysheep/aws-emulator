Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: 76ff8406b0469f2304631dabb9d126a811c54a13

# A WEEKLY budget is given no weekly period, so its "current period" is reported as the budget's whole lifetime

_Filed: 2026-12-27T09:29:33Z_
_Operation: DescribeBudgetSpend | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `76ff8406b0469f2304631dabb9d126a811c54a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate resolves a budget's period series from its `TimeUnit` in three places, and every one of them handles `DAILY`, `MONTHLY`, `QUARTERLY` (and `ANNUALLY` for the defaulted start) and falls through for everything else. `WEEKLY` — a value the model's `TimeUnit` enum declares and the crate's OWN generated catalog `TIME_UNIT_VALUES` lists — lands in those fall-through arms, where the crate's prose says only "a `TimeUnit` this emulator does not know yet" / "a time unit with no repeating period (`TIME_UNIT_ANNUALLY`, `TIME_UNIT_CUSTOM`)" belong.

The consequence is observable on the wire. `crate::state::period_start_shifted` answers `None` for `WEEKLY`, and `RETAINED_PERIODS` holds no `WEEKLY` row, so `retained_periods("WEEKLY", now)` is empty; `covered_periods` then falls back to `candidates = budget.time_period`, i.e. the single stored `TimePeriod`. For a budget written with no `TimePeriod` that period is the service's own default pair — the day of the write through `06/15/87 00:00 UTC` (`stamped_time_period`, state.rs:1099). `crate::state::current_period` is the last entry of `covered_periods`, so `DescribeBudgetSpend` reports that ~62-year span as the member the model documents as "The current period of the budget", where a `DAILY` budget gets the day in progress and a `MONTHLY` budget the month in progress.

The same single pseudo-period is what `Notification$ConsecutiveBreachCount` is counted over (`consecutive_breach_count`, state.rs:1318) and what `DescribeBudgetPerformanceHistory` reports as the whole history of a `WEEKLY` budget — that handler refuses only `ANNUALLY` (describe_budget_performance_history.rs:249), so a `WEEKLY` budget is served one record spanning six decades.

This is the crate contradicting its own census of which time units have no repeating period, not a missing feature: the branch exists, `WEEKLY` is simply absent from every arm while being present in the catalog the crate generates from the model.

## Evidence

Model — `smithy_query(query="shape", shape="TimeUnit")`:
  "values": ["DAILY", "WEEKLY", "MONTHLY", "QUARTERLY", "ANNUALLY", "CUSTOM"]
`Budget$TimeUnit` doc: "The length of time until a budget resets the actual and forecasted spend."
`DescribeBudgetSpendResponse$TimePeriod` doc (`smithy_query(query="doc", shape="DescribeBudgetSpendResponse", member="TimePeriod")`): "<p>The current period of the budget.</p>"

The crate knows WEEKLY — services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/ops/types/shared_types.rs:389:
  `pub const TIME_UNIT_VALUES: &[&str] = &["ANNUALLY", "CUSTOM", "DAILY", "MONTHLY", "QUARTERLY", "WEEKLY"];`

But every period arm drops it — src/state.rs:2664:
  `const RETAINED_PERIODS: [(&str, i64); 3] = [("DAILY", 60), ("MONTHLY", 13), ("QUARTERLY", 4)];`
src/state.rs:2712-2722 (`period_start_shifted`):
  `match time_unit { "DAILY" => ..., "MONTHLY" => month_start_shifted(current, shift), "QUARTERLY" => ..., _ => None, }`
src/state.rs:849-855 (`default_time_period_start`):
  `let (month, day) = match time_unit { "MONTHLY" => (month, 1), "QUARTERLY" => ..., "ANNUALLY" => (1, 1), _ => (month, day), };`

And the crate's own prose says that fall-through is for units it does not know — src/state.rs:838-839:
  "//! `CUSTOM` names no period length, so it takes the same boundary as `DAILY` ... A `TimeUnit` this emulator does not know yet takes that boundary too"
src/state.rs:2730-2732 (`retained_periods` doc):
  "EMPTY for a time unit with no repeating period ([`TIME_UNIT_ANNUALLY`], [`TIME_UNIT_CUSTOM`]) or one this emulator does not know: there is no series to count back over."

The fallback that produces the 62-year "period" — src/state.rs:2766-2769 (`covered_periods`):
  `let mut candidates = retained_periods(&budget.time_unit, now);`
  `if candidates.is_empty() { candidates = budget.time_period.clone().into_iter().collect(); }`
src/state/spend.rs:91-93 (`current_period`): `super::covered_periods(budget, now).pop()`
src/ops/describe_budget_spend.rs:305: `time_period: crate::state::current_period(&budget, now),`
Defaults that make up that period — src/state.rs:1099-1108 (`stamped_time_period`): `default_time_period_start(&budget.time_unit, at)` / `default_time_period_end()`, the latter being `midnight_at("2087-06-15T00:00:00Z")` (src/state.rs:826).

Test coverage: no test pins this. tests/all/budget_spend_reads.rs:219 drives a `time_unit: "WEEKLY"` row, but the only period assertion is tests/all/budget_spend_reads.rs:345-349 `assert!(covers(&body["TimePeriod"], at), ...)` — satisfied by any window containing `now`, so the width is unasserted. tests/all/budget_performance_history.rs:911-915 drives only `("daily", "DAILY"), ("monthly", "MONTHLY"), ("quarterly", "QUARTERLY")`, and tests/all/budget_performance_history.rs:201 panics `"this suite drives no time unit {other}"` for anything else.

## Steps to Reproduce

1. Boot the emulator from this checkout.
2. CreateBudget with `Budget` = {"BudgetName":"weekly","TimeUnit":"WEEKLY","BudgetType":"COST","BudgetLimit":{"Amount":"500","Unit":"USD"},"Metrics":["PublicOnDemandCost"]} and no `TimePeriod`.
3. DescribeBudgetSpend for that budget: the response's `TimePeriod` is {Start: midnight of the day of the write, End: 06/15/87 00:00 UTC} — the budget's entire stored lifetime — although the member is documented as "The current period of the budget".
4. Repeat with `"TimeUnit":"DAILY"` and `"TimeUnit":"MONTHLY"`: those report the day and the month in progress respectively, so only WEEKLY loses its period.
5. DescribeBudgetPerformanceHistory for the WEEKLY budget: one `BudgetedAndActualAmounts` record whose `TimePeriod` is the same ~62-year span, instead of a series of weeks (the handler refuses only `ANNUALLY`, src/ops/describe_budget_performance_history.rs:249).
