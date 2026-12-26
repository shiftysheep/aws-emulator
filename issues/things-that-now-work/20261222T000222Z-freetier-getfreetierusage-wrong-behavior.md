Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 863b91959adc00f9ef9fcd306075ee3c3b444fc2

# The magnitude EQUALS and GREATER_THAN_OR_EQUAL branches of DimensionValue::matches use two different notions of equality, neither the one the function documents

_Filed: 2026-12-22T00:02:22Z_
_Operation: GetFreeTierUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `863b91959adc00f9ef9fcd306075ee3c3b444fc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetFreeTierUsage` evaluates every `Dimensions` comparison through `crate::state::DimensionValue::matches`, which the crate names as "This crate's one statement of which match option compares HOW". Its own doc states the numeric rule as: a magnitude compares "by order (MATCH_GREATER_THAN_OR_EQUAL) or by equality, which for a magnitude means the two numbers differ by less than a double's step" (src/state.rs:441-443).

The code under that sentence implements two inconsistent rules in the same `match` arm (src/state.rs:467-473):

* `EQUALS` (the `else` branch) compares with a FIXED ABSOLUTE tolerance, `(value - wanted).abs() < f64::EPSILON`. `f64::EPSILON` is the step between 1.0 and the next representable double, not the step at the magnitude being compared, so this is "a double's step" only for values near 1.0. For the magnitudes `USAGE_PERCENTAGE` actually takes on the stored rows (13.33 … 90.0, from `UsageRecord::usage_percentage`, src/state.rs:388-393, over the seeded records at src/state.rs:1569-1646) the real step is one to two orders of magnitude LARGER than the tolerance applied, so two doubles that differ by less than a double's step — which the doc says compare equal — compare unequal; below 1.0 the tolerance is looser than a step, so distinct magnitudes compare equal.
* `GREATER_THAN_OR_EQUAL` compares with `value >= wanted`, exact, with no tolerance at all — although that option's own meaning includes equality.

So one function answers the question "are these two magnitudes equal?" two different ways depending on which option was asked: for a record percentage `p` and a filter value `w` with `p < w` and `|p - w| < f64::EPSILON`, `MatchOptions: ["EQUALS"]` selects the record (the crate calls them equal) while `MatchOptions: ["GREATER_THAN_OR_EQUAL"]` does not (the crate calls `p` smaller). Two options the model declares over the same pair of numbers cannot both be right, and neither matches the rule stated three lines above them. The defect is that the one documented statement of the comparison and the two branches implementing it disagree; the fix is to make the branches and the sentence state one notion of magnitude equality, not to invent a new tolerance.

## Evidence

The documented rule, services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:438-447:
```
    /// This crate's one statement of which match option compares HOW: text by
    /// prefix ([`MATCH_STARTS_WITH`]), suffix ([`MATCH_ENDS_WITH`]), inner run
    /// ([`MATCH_CONTAINS`]) or the whole value ([`MATCH_EQUALS`]), and a
    /// magnitude by order ([`MATCH_GREATER_THAN_OR_EQUAL`]) or by equality,
    /// which for a magnitude means the two numbers differ by less than a
    /// double's step. `GetFreeTierUsage` evaluates every `Dimensions`
    /// comparison through it, ...
```

The code under it, src/state.rs:467-473:
```
            (Self::Number(value), Self::Number(wanted)) => {
                if option == MATCH_GREATER_THAN_OR_EQUAL {
                    value >= wanted
                } else {
                    (value - wanted).abs() < f64::EPSILON
                }
            }
```
`f64::EPSILON` is a single absolute constant (the step at 1.0), so it is not "a double's step" for the values compared, and the branch beside it (`value >= wanted`) applies no tolerance at all — the two branches therefore disagree about whether two numbers within `f64::EPSILON` are equal.

The only caller, src/ops/get_free_tier_usage.rs:648-660, routes every `Dimensions` comparison through it and restates nothing:
```
fn matches_dimension(
    record: &crate::state::UsageRecord,
    comparison: &CheckedComparison<'_>,
) -> bool {
    record
        .dimension_value(comparison.key)
        .is_some_and(|value| {
            comparison
                .wanted
                .iter()
                .any(|wanted| value.matches(wanted, comparison.option))
        })
}
```

The values compared on the numeric dimension, src/state.rs:388-393:
```
    pub fn usage_percentage(&self) -> f64 {
        if self.limit == 0.0 {
            return 0.0;
        }
        self.actual_usage_amount / self.limit * 100.0
    }
```
(e.g. the seeded EC2 row `actual_usage_amount: 350.0 / limit: 750.0` at src/state.rs:1571-1583, whose percentage is a 17-significant-digit double a filter value of at most 20 characters — `Values`' member is `@length(min 1, max 20)`, `smithy_query(query="shape",shape="Values")` — can name on either side of by less than one step.)

Test coverage of both sides that must keep its current outcomes: tests/all/dimension_decode.rs `one_magnitude_selects_the_same_records_however_it_is_spelled` and `a_finite_magnitude_is_still_read_however_extreme`, tests/all/free_tier.rs `a_dimensions_filter_selects_exactly_the_matching_records`, tests/all/shared_rules.rs `every_dimension_filters_by_the_value_the_crate_states_for_it` — all of which compute their expectations from the same two comparisons and so pin neither side against the documented rule.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:438-447 — the crate's one statement of the magnitude comparison: equality "for a magnitude means the two numbers differ by less than a double's step".
2. Read src/state.rs:467-473 — the `EQUALS` branch compares with the fixed absolute constant `f64::EPSILON` (the step at 1.0, not at the value being compared), while the `GREATER_THAN_OR_EQUAL` branch beside it compares exactly with `value >= wanted`.
3. Take any record percentage `p` from src/state.rs:388-393 over the seeded rows and a filter value `w` with `p < w` and `|p - w| < f64::EPSILON`: send `GetFreeTierUsage` with `{"filter":{"Dimensions":{"Key":"USAGE_PERCENTAGE","Values":["<w>"],"MatchOptions":["EQUALS"]}}}` — the record is selected, because the crate calls the two numbers equal.
4. Send the same request with `"MatchOptions":["GREATER_THAN_OR_EQUAL"]` — the record is NOT selected, although an option that includes equality must select every record the crate's own equality notion calls equal.
5. Compare both answers with the sentence at src/state.rs:441-443: for the magnitudes `USAGE_PERCENTAGE` takes on the stored rows (13.33 … 90.0) a double's step is one to two orders of magnitude larger than `f64::EPSILON`, so numbers the sentence calls equal are reported unequal, and below 1.0 numbers it calls distinct are reported equal.
