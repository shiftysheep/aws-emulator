Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 6695f92864f4961f73d516af98bbeb6c98998daa

# ListPlans' nextToken is a positional index, not the ARN its own store doc says it names, so a plan deleted mid-walk is never listed

_Filed: 2026-12-20T08:04:05Z_
_Operation: ListPlans | Class: pagination_

> _Note: this issue was identified against the code base at commit `6695f92864f4961f73d516af98bbeb6c98998daa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The plan store documents its pagination token as naming the ARN to resume from, but `page_of_plans` issues (and `serialised_position` decodes) a plain decimal INDEX into the filtered `plans.values()` sequence. Because the index is positional rather than keyed, any plan that leaves (or joins) the listing between two pages shifts every later position, so a walk of `ListPlans` can silently omit a plan the caller never saw.

Concretely, with three plans A < B < C by ARN: `ListPlans{maxResults:1}` serves [A] and issues `nextToken: "1"`; `DeletePlan(A)` leaves [B, C]; `ListPlans{maxResults:1, nextToken:"1"}` resolves offset 1 against the now 2-entry sequence and serves [C]. B is never served on any page of the walk even though it was stored throughout and the walk terminated normally (`nextToken` null). With the ARN-named token the store's own doc describes, the resume point would still have been B.

The same positional token is used by `ListPlansInRegion` (the other caller of `page_of_plans`) and by `ListPlanExecutions`, whose list is built newest-first (`plan.executions.iter().rev()`), so a newly started execution shifts every position the other way and a resumed page re-serves an entry page one already served.

## Evidence

The store states one token design:

```
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1667
    /// Plans by ARN, at most [`MAX_PLANS`] of them. A `BTreeMap` so `ListPlans` pages in
    /// a stable order and a token can simply name the ARN to resume from.
    pub plans: BTreeMap<String, StoredPlan>,
```

The code implements another — a decimal index, decoded by position:

```
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:696
/// A position leaves this service as the decimal rendering of the index the next page
/// starts at, which is ASCII digits and nothing else ...
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:703
fn serialised_position(token: &str) -> Option<usize> {
```

and sliced positionally, with the next token being the end INDEX:

```
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1739
        let selected: Vec<&StoredPlan> = self
            .plans
            .values()
            .filter(|record| include(record))
            .collect();
        let total = selected.len();
...
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1748
        let end = offset.saturating_add(page_size).min(total);
        let plans = selected
            .get(offset..end)
...
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1755
        Some((plans, (end < total).then(|| end.to_string())))
```

`ListPlans` feeds that decoded position straight in:

```
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_plans.rs:146
        let offset = crate::state::next_token_offset(input.next_token.as_deref())
            .map_err(crate::scaffolded::Scaffolded::validation)?;
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_plans.rs:159
        let Some((plans, next_token)) = state.lock().page_of_plans(offset, page_size, |_| true)
```

and the reversed execution listing does the same:

```
services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_plan_executions.rs:192
        let selected: Vec<&crate::state::StoredExecution> = plan
            .executions
            .iter()
            .rev()
```

Test coverage: `tests/all/plan_listing_pagination_tokens.rs` (`a_plan_listing_token_is_a_position_in_the_list_it_pages`, `the_token_a_plan_listing_issues_resumes_its_walk`) and `tests/all/pagination_token_refusal.rs` exercise token form and resumption, but no case mutates the listing between two pages, so the skip above is uncovered.

## Steps to Reproduce

1. CreatePlan three plans whose minted ARNs sort A < B < C (the suffix comes from the store seed, so create them in one process and read the ARNs back from the responses).
2. Call ListPlans with maxResults=1 — the response carries plan A and nextToken "1".
3. Call DeletePlan with plan A's ARN.
4. Call ListPlans with maxResults=1 and nextToken="1" — the response carries plan C and a null nextToken.
5. Observe that plan B appeared on no page of the walk although it was stored the whole time, while state.rs:1667 says the token names the ARN to resume from.
