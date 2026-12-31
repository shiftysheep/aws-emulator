Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 93f4c1742856112ba8f60ae2ba317130fb6f217a

# The organization lifecycle handler states that only GetOrganizationRecommendation observes the shared write, while its account-level twin names both the single read and the listing

_Filed: 2026-12-30T10:44:50Z_
_Operation: UpdateOrganizationRecommendationLifecycle | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `93f4c1742856112ba8f60ae2ba317130fb6f217a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::apply_lifecycle_update` is the crate's ONE statement of the lifecycle write, shared by both `Update…Lifecycle` operations. Each of the two handlers also states, in its own header, WHICH reads observe that write — and the two statements disagree.

`UpdateRecommendationLifecycle` says the write is observed by its single read AND its listing ("A following `GetRecommendation` / `ListRecommendations` reports the new values"). `UpdateOrganizationRecommendationLifecycle`, describing the SAME shared write over the organization entry, names only the single read ("A following `GetOrganizationRecommendation` reports the new values").

The crate's own code refutes the narrower claim. `ListOrganizationRecommendations` builds every row through `organization_recommendation_summary`, which destructures `crate::state::recommendation_summary` and keeps `lifecycle_stage` and `last_updated_at` — the very two members `apply_lifecycle_update` replaces. So the organization listing reports the new values exactly as the account-level listing does. Worse, `lastUpdatedAt` is also what `ListOrganizationRecommendations` FILTERS on (`afterLastUpdatedAt` / `beforeLastUpdatedAt`, `RecommendationFilters::keeps`), so the write changes WHICH rows that listing reports and not only what each row says.

No response changes either way: the listing already reports the written members. The defect is that the crate states the observable effect of one shared write twice, once per handler, and the organization-level copy is narrower than the behaviour its own listing implements — so a maintainer auditing what an organization lifecycle update is observable through reads this sentence and never looks at `ListOrganizationRecommendations`, which is both a reader and a filterer of the stamped member. The fix is to state the same reader set the account-level handler states, leaving every response and every existing test unchanged.

## Evidence

The narrower claim — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/update_organization_recommendation_lifecycle.rs:7-11`:

```
//! `lifecycleStage`, `updateReason` and `updateReasonCode` onto the stored
//! [`crate::state::OrganizationRecommendationEntry`], stamps `lastUpdatedAt`
//! from the clock, and sets `resolvedAt` when (and only when) the new stage is
//! `resolved`. A following `GetOrganizationRecommendation` reports the new
//! values.
```

The account-level twin, describing the SAME shared write — `src/ops/update_recommendation_lifecycle.rs:6-14`:

```
//! and `updateReasonCode` onto the stored
//! [`crate::state::RecommendationEntry`], stamps `lastUpdatedAt` from the clock,
//! and sets `resolvedAt` when (and only when) the new stage is `resolved`. A
//! following `GetRecommendation` / `ListRecommendations` reports the new values.
//! That guard and that write are [`crate::state::lifecycle_update_conflict`] and
//! [`crate::state::apply_lifecycle_update`], shared with the organization-level
//! `UpdateOrganizationRecommendationLifecycle`, which applies the same rule to
//! its own entry type.
```

The write itself — `src/state.rs:926-933`:

```
    let updated_at = now_millis();
    let members = entry.lifecycle_members();
    *members.lifecycle_stage = Some(lifecycle_stage.to_string());
    *members.update_reason = update_reason.map(str::to_string);
    *members.update_reason_code = update_reason_code.map(str::to_string);
    *members.last_updated_at_millis = updated_at;
    *members.resolved_at_millis =
        (lifecycle_stage == LIFECYCLE_STAGE_RESOLVED).then_some(updated_at);
```

The organization listing reporting those same members — `src/ops/list_organization_recommendations.rs:320-333` maps every row through `organization_recommendation_summary(entry, …)`, whose body at `:142-163` destructures `crate::state::recommendation_summary(entry, …)` keeping `lifecycle_stage` and `last_updated_at`; those come from `src/state.rs:1108-1122`:

```
    let lifecycle = recommendation_lifecycle(entry);
    RecommendationSummary {
        …
        lifecycle_stage: lifecycle.lifecycle_stage,
        …
        last_updated_at: Some(lifecycle.last_updated_at),
```

And the same listing SELECTS on the stamped member — `src/state.rs:1601-1602`:

```
            && after.is_none_or(|bound| row.last_updated_at_millis >= bound)
            && before.is_none_or(|bound| row.last_updated_at_millis <= bound)
```

reached from `src/ops/list_organization_recommendations.rs:323` `.filter(|(_, entry)| filters.keeps(*entry))`.

Test coverage that must stay unchanged: `tests/all/shared_lifecycle_write.rs` drives both levels over the same table but reads back only each level's SINGLE read (`fn read_path` at `:75-81` resolves `/v1/organization-recommendations/{id}`), so nothing in the suite pins what the organization LISTING reports after a lifecycle update; the listing itself is covered by `tests/all/organization_recommendations.rs` and `tests/all/organization_recommendation_lifecycle.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/update_organization_recommendation_lifecycle.rs` and read lines 7-11: the handler states that "A following `GetOrganizationRecommendation` reports the new values".
2. Open `src/ops/update_recommendation_lifecycle.rs` and read lines 8-10: the handler for the SAME shared write (`crate::state::apply_lifecycle_update`, named in both headers) states "A following `GetRecommendation` / `ListRecommendations` reports the new values".
3. Open `src/ops/list_organization_recommendations.rs:320-333` and follow `organization_recommendation_summary` at `:142-163` into `crate::state::recommendation_summary` (`src/state.rs:1108-1122`): the listing reports `lifecycleStage` and `lastUpdatedAt` for every row, i.e. two of the members `apply_lifecycle_update` replaces at `src/state.rs:928-931`.
4. Observe at `src/state.rs:1601-1602`, reached from `list_organization_recommendations.rs:323`, that `lastUpdatedAt` is also the member `afterLastUpdatedAt`/`beforeLastUpdatedAt` select on — so the write changes which rows the organization listing reports, which the handler's sentence does not mention at all.
