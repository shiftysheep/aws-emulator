Issue-Source: trace-sweep-divergence
Issue-Trace: budgets-cost-budget-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: budgets-cost-budget-lifecycle budgets-planned-budget-limits
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets|DescribeBudgetPerformanceHistory|2xx->2xx|$.BudgetPerformanceHistory.BudgetedAndActualAmountsList[*].BudgetedAmount.Amount
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: 57c5ecca6b558798f61704856355d336835049aa

# DescribeBudgetPerformanceHistory re-spells BudgetedAmount into decimal form

> _Note: this issue was identified against the code base at commit `57c5ecca6b558798f61704856355d336835049aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBudgetPerformanceHistory

## Description
Cause 1 of 1: `DescribeBudgetPerformanceHistory` returns `BudgetPerformanceHistory.BudgetedAndActualAmountsList[].BudgetedAmount.Amount` re-spelled into a forced decimal form instead of the spelling the budget's limit is held under.

AWS: `Spend$Amount` targets `com.amazonaws.budgets#NumericValue`, which is a STRING (`@length(min: 1)`, `@pattern ^([0-9]*\.)?[0-9]+$`) — not a numeric type (Smithy: `Spend.Amount -> NumericValue`, string, pattern `^([0-9]*\.)?[0-9]+$`; `Spend` doc: "A Spend for 3 USD of costs has ... An Amount of 3"). The recorded responses show the budgeted side of a performance-history record carrying the amount exactly as the limit was written for that period: a budget/planned-limit amount written as an integer string comes back as that same integer string (recorded `"Amount": "250"`), with no fractional part appended. The amount string is therefore the value as held for the budget's limit for that period, copied through, and only the service-measured actual side is reported in whatever form the service derives. Status is 200 and the body is otherwise identical.

Emulator: answers 200 but reports `BudgetedAmount.Amount` as `"250.0"` where the recording has `"250"` — a one-character-class divergence in the JSON string value at `$.BudgetPerformanceHistory.BudgetedAndActualAmountsList[0].BudgetedAmount.Amount`. The cause is `services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/state.rs`: `reported_numeric_value` (lines 2741-2762) deliberately rewrites every amount as `{whole}.{fraction}`, defaulting the fractional part to `0`, and `amounts_in_period` (line 2825, documented at lines 2817-2820) routes the BUDGETED figure through that same respelling rather than reporting the stored limit's spelling.

Why: a client that reads `BudgetedAmount.Amount` and compares it to the amount it supplied in `CreateBudget`/`UpdateBudget`/`PlannedBudgetLimits` (string equality, a checksum over the response, a recorded-vs-live diff, or a decimal parser that is strict about trailing fractional digits) sees a budgeted amount it never set. Budget-reconciliation tooling that joins performance-history records back to the configured limit by amount string stops matching, and snapshot/contract tests of this operation fail against the emulator while passing against AWS.

Fix: the response-shaping path for this operation's budgeted figure — `state::amounts_in_period`, which should carry the budget's limit amount for the period through verbatim (as the stored `NumericValue` string) instead of passing it to `state::reported_numeric_value`. The forced-decimal respelling, if it is right for the figures the service MEASURES, must not be applied to the caller-supplied budgeted amount.

Traces: budgets-cost-budget-lifecycle#task#7 (representative) and budgets-planned-budget-limits#task#4 — the same cluster, one through a budget's `BudgetLimit` and one through its `PlannedBudgetLimits`, both reporting `250.0` for a recorded `250`. No open issue covers this (no budgets issues are filed).

## Evidence
Replay verdict: mismatch, expected_status 200, actual_status 200.
Detail: `$.BudgetPerformanceHistory.BudgetedAndActualAmountsList[0].BudgetedAmount.Amount: value_mismatch (expected '250', got '250.0')`.
Affected steps in the cluster: budgets-cost-budget-lifecycle#task#7, budgets-planned-budget-limits#task#4 (affected_count 2).

Expected (recorded AWS): `BudgetedAndActualAmountsList[0].BudgetedAmount.Amount` is the limit amount's own string spelling — an integer-written limit reads back with no fractional part (`"250"` in this recording; the digits themselves are the request's value, not part of the requirement).
Actual (emulator): `"250.0"` — every amount is rewritten to `{whole}.{fraction}` with `fraction` defaulted to `"0"`.

Code: services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/state.rs:2741-2762 (`reported_numeric_value`), :2825 (`amounts_in_period`), and services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/ops/describe_budget_performance_history.rs:270-280 (the map that builds each `BudgetedAndActualAmounts`).
Model: Smithy `com.amazonaws.budgets#Spend.Amount` -> `NumericValue` (string, `@pattern ^([0-9]*\.)?[0-9]+$`), i.e. the wire value is a string the service carries, not a number it formats.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout.
2. Replay fixture `budgets-cost-budget-lifecycle`, step `task#7` (the `DescribeBudgetPerformanceHistory` read that follows the budget's creation with an integer-spelled limit).
3. Compare `$.BudgetPerformanceHistory.BudgetedAndActualAmountsList[0].BudgetedAmount.Amount` against the recording: the emulator returns the amount with a `.0` fractional part appended where the recording carries the integer spelling.
4. Repeat with fixture `budgets-planned-budget-limits`, step `task#4`, which reaches the same path through `PlannedBudgetLimits`.
5. Both steps answer HTTP 200; the only divergence is the amount string.
