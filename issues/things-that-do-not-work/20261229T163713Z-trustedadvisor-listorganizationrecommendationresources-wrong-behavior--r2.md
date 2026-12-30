Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# resource_summary's census says "BOTH resource lists" and names two readers, while a third handler reports the same projection and says so in its own comment

_Filed: 2026-12-29T16:37:13Z_
_Operation: ListOrganizationRecommendationResources | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::resource_summary` is the crate's ONE projection of a stored `ResourceEntry`, and both its own doc and the `crate::state` module header enumerate its readers as exactly the two resource lists (`ListRecommendationResources` and `ListOrganizationRecommendationResources`), concluding "Reporting the two views from one projection is what makes them unable to disagree about a resource".

There is a third reader: `ListRecommendationsForResource` builds every `RecommendationForResourceSummary` row by destructuring `crate::state::resource_summary(resource)`, and its own comment calls that function "the ONE projection of a stored resource" whose members "this row shares with the resource lists". So the crate has three views built off the projection and two censuses that claim two, naming the third nowhere.

No response is wrong today; the defect is that the stated scope of the shared projection no longer matches its callers, so the guarantee the census words ("the two views … cannot disagree") under-reports what the one projection now holds together, and a future change reasoning from it would overlook the row `ListRecommendationsForResource` reports.

## Evidence

The census in the crate's one home for the projection — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1200-1209:
```
/// This is the projection of a [`ResourceEntry`] that BOTH resource lists
/// report — `ListRecommendationResources` over one recommendation's resources
/// and `ListOrganizationRecommendationResources` over the member accounts'
/// resources an organization recommendation aggregates — so it is stated here
/// ONCE, … Reporting the two views from one projection is what makes them unable
/// to disagree about a resource, instead of agreeing only while two copies of
/// the projection happen to be written identically.
```
and the same claim in the module header — state.rs:104-110:
```
//! The two levels' READ of one stored [`ResourceEntry`] lives here for the same
//! reason: [`resource_summary`] is the projection both resource lists report,
```

The third reader, which states its own role plainly — src/ops/list_recommendations_for_resource.rs:145-164:
```
    // Taken from [`crate::state::resource_summary`], the ONE projection of a
    // stored resource, and destructured by NAME — as
    // `crate::state::organization_resource_summary` does — so the four members
    // this row shares with the resource lists reach it exactly as that
    // projection computed them, …
    let RecommendationResourceSummary {
        status,
        last_updated_at,
        exclusion_status,
        metadata,
        …
    } = crate::state::resource_summary(resource);
```

So `resource_summary` has three call sites in this crate (list_recommendation_resources.rs:290, state.rs:1261 via `organization_resource_summary` for the organization list, and list_recommendations_for_resource.rs:164) while both censuses name two.

Test coverage: tests/all/shared_resource_view.rs and tests/all/recommendations_for_resource.rs pin that the three views agree member-for-member, so the code is covered and only the census text is stale.

## Steps to Reproduce

1. Read services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1200-1209 and state.rs:104-110 — both say the projection is reported by "BOTH resource lists" / "the two views", naming ListRecommendationResources and ListOrganizationRecommendationResources.
2. Grep the crate for `resource_summary(` and find the third caller at src/ops/list_recommendations_for_resource.rs:164.
3. Read the comment above it (lines 145-153): it calls `crate::state::resource_summary` "the ONE projection of a stored resource" and says the row shares four members with the resource lists.
4. Observe that the projection now has three reporting views while its two censuses enumerate two.
