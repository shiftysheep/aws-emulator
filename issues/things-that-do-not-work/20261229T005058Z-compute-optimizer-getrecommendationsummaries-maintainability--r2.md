Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 55ac1d74f7be0aab23b07795817d052908c741ce

# GetRecommendationSummaries hand-rolls crate::state::percentage_of instead of calling the crate's one savings-percentage rule

_Filed: 2026-12-29T00:50:58Z_
_Operation: GetRecommendationSummaries | Class: maintainability_

> _Note: this issue was identified against the code base at commit `55ac1d74f7be0aab23b07795817d052908c741ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every savings percentage this crate reports is computed by `crate::state::percentage_of` — the volume, instance, Auto Scaling group, Lambda function, license, ECS service, RDS and idle analyses, and the recommendation EXPORT, all call it. `GetRecommendationSummaries` is the one surface that re-implements the same rule inline: its private `savings_opportunity` divides, multiplies by 100 and rounds through its own `rounded_money`, which is itself a one-line alias of `crate::state::round_hundredths`. So the "savings as a percentage of monthly cost, zero where there is no cost, rounded to the cent" rule exists twice in this crate and the two copies can drift — they already do in their zero guard (`current_monthly_cost > 0.0` here versus `whole == 0.0` in state.rs). The summary reader's own `rounded_money` doc already states that the rounding half of the rule belongs in `crate::state`; the percentage half was left behind. Collapsing `savings_opportunity` onto `crate::state::percentage_of` and dropping the `rounded_money` alias leaves every response unchanged, since every `current_monthly_cost`/`idle_monthly_cost` this handler sums is a non-negative price from the stored analysis, for which the two guards agree.

## Evidence

The crate's one rule, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:2072-2079:
```
/// `part` as a percentage of `whole`, to two decimal places; zero when `whole` is zero,
/// because no percentage of nothing is defined.
pub fn percentage_of(part: f64, whole: f64) -> f64 {
    if whole == 0.0 {
        return 0.0;
    }
    round_hundredths(part / whole * 100.0)
}
```
The second copy, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_recommendation_summaries.rs:779-789 and 799-804:
```
fn savings_opportunity(savings: f64, current_monthly_cost: f64) -> SavingsOpportunity {
    let percentage = if current_monthly_cost > 0.0 {
        rounded_money(savings / current_monthly_cost * 100.0)
    } else {
        0.0
    };
```
```
/// A money (or percentage) figure to the cent, so summing stored prices cannot report a
/// figure like `140.16000000000003`. One cent-rounding rule for the whole service, in
/// `crate::state` beside the analysis whose prices it rounds.
fn rounded_money(value: f64) -> f64 {
    crate::state::round_hundredths(value)
}
```
Every other site routes through the shared rule: state/volumes.rs:313, state/instances.rs:473, state/auto_scaling_groups.rs:190, state/functions.rs:615, state/licenses.rs:310, state/ecs_recommendations.rs:489, state/idle.rs:126, state/export.rs:1892 and state.rs:3687.

Test coverage of the duplicated copy: tests/all/recommendation_summaries.rs, tests/all/summary_block_sets.rs, tests/all/summary_roll_up_shape.rs, tests/all/idle_recommendation_summaries.rs, tests/all/tracked_resource_type_summaries.rs and tests/all/classified_resource_type_summaries.rs all assert the `savingsOpportunity`, `idleSavingsOpportunity` and `aggregatedSavingsOpportunity` blocks this helper builds.

## Steps to Reproduce

1. Read `crate::state::percentage_of` at services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:2072-2079.
2. Read `savings_opportunity` and `rounded_money` at services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_recommendation_summaries.rs:779-789 and 799-804 — the same divide/×100/round-to-cent rule, with a `> 0.0` guard instead of the shared `== 0.0` one.
3. `grep -rn 'percentage_of(' src/` shows nine call sites in `state/`, none of them this handler: the summary reader is the only savings surface that does not use the shared rule.
