Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: bffd182568111dd0e9cfa90568480905824d6020

# The page-size ceiling census claims each listing passes its own ceiling to max_results_refusal, while only ListAccountActivities ever consults it

_Filed: 2026-12-29T07:10:45Z_
_Operation: ListAccountActivities | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bffd182568111dd0e9cfa90568480905824d6020`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` is where this crate keeps the one statement of the page-size bound, and two of its sentences describe a two-listing mechanism that the code wires to exactly ONE listing.

1. `ACTIVITIES_MAX_RESULTS_CEILING`'s doc closes with "so each listing passes its own ceiling to [`max_results_refusal`] instead of this being read off the member". There is only one call of `max_results_refusal` in the whole crate — `src/ops/list_account_activities.rs:169`. `GetFreeTierUsage`, the other paginated listing, passes no ceiling to it and never calls it: its only use of the member is `crate::state::page_size(input.max_results)`.
2. `MAX_RESULTS_MEMBER`'s doc says it is "The member a page-size refusal names, as both listings' inputs spell it", though a page-size refusal can only ever be raised for one of the two listings, so only one of them ever names that member in a refusal.

Nothing on the wire is wrong today: `GetFreeTierUsage`'s own ceiling is the modelled `@range(1..1000)` maximum, which the framework's constraint walk already enforces in front of the handler, so there is no difference left for it to enforce — which is exactly the fact the same paragraph states in passing ("the usage listing serves the modelled maximum") and then contradicts by generalising over "each listing". The defect is that the census a later change to the pagination bound is made against describes a per-listing hand-off that only one listing participates in: a reader of `max_results_refusal` concludes both listings route their page size through it and that the usage listing therefore already has a ceiling check, when the usage handler has no such line at all.

The crate shows it knows how to scope a one-listing property when the property really is per-listing: the sibling sentence next door, `ACTIVITIES_INVALID_NEXT_TOKEN`, states "The two listings do not share one sentence: each states the one the live service answers it with, so the wording is a property of the operation that states it". The ceiling doc states the opposite shape of claim for a value only one listing holds.

This is not a request to add a ceiling check to `GetFreeTierUsage`, nor to change `ACTIVITIES_MAX_RESULTS_CEILING`: the bound and the responses stay exactly as they are. It is the crate describing a mechanism its own code does not have.

## Evidence

The claim, services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:765-775:
```
/// The largest page `ListAccountActivities` SERVES, which is smaller than the
/// maximum the model declares for the member it is asked through (`MaxResults`
/// is `@range(1..1000)` —
/// `smithy_query(query="shape",shape="MaxResults")`).
///
/// The live listing serves a page size of 100 and refuses 101, so the ceiling a
/// caller of this listing has to respect is this one and not the modelled 1000.
/// It is a property of the LISTING rather than of the member's shape — the usage
/// listing serves the modelled maximum — so each listing passes its own ceiling
/// to [`max_results_refusal`] instead of this being read off the member.
pub const ACTIVITIES_MAX_RESULTS_CEILING: i32 = 100;
```
and state.rs:762-763:
```
/// The member a page-size refusal names, as both listings' inputs spell it.
const MAX_RESULTS_MEMBER: &str = "maxResults";
```
with the helper they describe, state.rs:777-794:
```
/// Whether a request's `maxResults` is above `ceiling`, the largest page the
/// listing it was asked of serves, and the message refusing it when it is.
...
pub fn max_results_refusal(ceiling: i32, max_results: i32) -> Option<String> {
    (max_results > ceiling)
        .then(|| crate::service::validation::above_ceiling(MAX_RESULTS_MEMBER, ceiling))
}
```

The ONLY listing that passes a ceiling — src/ops/list_account_activities.rs:166-174:
```
        // The page size this LISTING serves is its own bound, smaller than the
        // maximum the model declares for the member, and it is applied before
        // anything is paged.
        if let Some(message) = crate::state::max_results_refusal(
            crate::state::ACTIVITIES_MAX_RESULTS_CEILING,
            input.max_results,
        ) {
            return Err(refusal(message));
        }
```

The other listing passes none — src/ops/get_free_tier_usage.rs:164-167, its one and only use of `maxResults`:
```
        // The token names the position the next page begins at, so a page
        // resumes exactly where its predecessor stopped. Checked against the
        // records the offset indexes into, below, where they are in hand.
        let page_size = crate::state::page_size(input.max_results);
```
A whole-crate grep for `max_results_refusal` resolves to three lines only: its doc reference (state.rs:774), its definition (state.rs:791) and the single call site (list_account_activities.rs:169) — no occurrence in `src/ops/get_free_tier_usage.rs`.

The sibling doc that DOES scope a one-listing property, state.rs:869-877:
```
/// What `ListAccountActivities` states for that same condition, and it states it
/// VERBATIM — no envelope.
///
/// The two listings do not share one sentence: each states the one the live
/// service answers it with, so the wording is a property of the operation that
/// states it and not of the condition alone ...
pub const ACTIVITIES_INVALID_NEXT_TOKEN: &str = "Invalid nextToken";
```

Test coverage: `tests/all/activity_plane_refusals.rs:107-161` pins the ceiling for the ACTIVITIES listing alone (it asserts `ACTIVITIES_MAX_RESULTS_CEILING < MODELLED_MAX_RESULTS`, then that `ACTIVITIES_MAX_RESULTS_CEILING + 1`, `+ 2` and `* 2` are refused and `- 1`/the ceiling itself are served); no suite drives a page-size refusal out of `GetFreeTierUsage`, because no code path in it can raise one. Correcting the two sentences changes no response and no test.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:772-774 — "so each listing passes its own ceiling to [`max_results_refusal`] instead of this being read off the member".
2. Grep the crate for `max_results_refusal`: the only call site is src/ops/list_account_activities.rs:169; src/ops/get_free_tier_usage.rs contains no occurrence.
3. Read src/ops/get_free_tier_usage.rs:164-167 — the usage listing's only use of the member is `crate::state::page_size(input.max_results)`, with no ceiling passed anywhere.
4. Read state.rs:762 — "The member a page-size refusal names, as both listings' inputs spell it" — although only the activities listing can ever raise such a refusal.
5. Compare with state.rs:869-877, where the crate states the per-listing scope of the sibling sentence explicitly ("The two listings do not share one sentence").
