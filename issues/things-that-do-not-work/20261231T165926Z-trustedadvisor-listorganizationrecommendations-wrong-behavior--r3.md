Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 382869f9498259ac6942682151d5c4f771c18708

# The organization listing's projection doc claims it cannot disagree with the account-level views of the same check, which the state module, the write and two tests all deny

_Filed: 2026-12-31T16:59:26Z_
_Operation: ListOrganizationRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `382869f9498259ac6942682151d5c4f771c18708`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`list_organization_recommendations.rs` states, as the justification for reading every member through the one shared projection, that the organization-level summary and "the account-level views of the same check's recommendation" *cannot disagree*. That is false for the five lifecycle members both levels declare (`lifecycleStage`, `updateReason`, `updateReasonCode`, `lastUpdatedAt`, `resolvedAt`): the crate stores an organization recommendation as a SEPARATE entry from the member accounts' recommendations, and `apply_lifecycle_update` writes exactly one entry per request. After `UpdateRecommendationLifecycle` moves a member recommendation (or `UpdateOrganizationRecommendationLifecycle` moves the organization one), `ListRecommendations` and `ListOrganizationRecommendations` report DIFFERENT values for members both shapes declare — which the state module documents as the intended design and which two suites pin.

Sharing one projection function guarantees the two views apply the same *rules* to the members; it does not and cannot make the two entries carry the same *values*. The sentence as written asserts the stronger, false invariant, next to a clause about the single read of the same organization recommendation (which genuinely cannot disagree, because it is the same entry), so the two halves of one sentence make incompatible claims. A future change that "restored" the stated invariant — propagating a lifecycle write from one level to the other — would reverse the documented design and break the pinned tests.

## Evidence

The claim, in the organization listing's own projection doc:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_organization_recommendations.rs:125-129`
```
/// Every member of this shape comes from
/// [`crate::state::recommendation_summary`], the ONE projection of a stored
/// recommendation all four recommendation views of this service report, so this
/// summary and the single read of one organization recommendation — and the
/// account-level views of the same check's recommendation — cannot disagree. The
```

The crate's own statement of the opposite, on the stored entry:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:694-696`
```
/// Its lifecycle stage, update reason and resolution instant are its OWN: an
/// organization recommendation is a separate resource from the member accounts'
/// recommendations, so moving one does not move the other.
```

The code that makes it so — one entry per write, no propagation:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:929-943` (`apply_lifecycle_update`) takes `entry: &mut Entry` and writes only `*members.lifecycle_stage`, `*members.update_reason`, `*members.update_reason_code`, `*members.last_updated_at_millis`, `*members.resolved_at_millis` on that one entry; `update_organization_recommendation_lifecycle.rs:235-271` resolves only `state.organization_recommendations` and `update_recommendation_lifecycle.rs:248-277` only `state.recommendations`.

Existing tests that pin the disagreement:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/tests/all/organization_recommendation_lifecycle.rs:578-581`
```
// The write is confined to the organization recommendation the
// identifier named: every other one still reports its seeded stage,
// and so does the account-level recommendation of the same check,
// which is a separate resource with its own lifecycle operation.
```

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/tests/all/organization_recommendation_accounts.rs:352-354`
```
// Each enrolled account's own lifecycle stage is what its summary reports:
// the members are separate resources, not copies of the organization
// recommendation's stage.
```

## Steps to Reproduce

1. Read `src/ops/list_organization_recommendations.rs:125-129` — the organization summary "and the account-level views of the same check's recommendation — cannot disagree".
2. Read `src/state.rs:694-696` — the organization recommendation's lifecycle members "are its OWN ... so moving one does not move the other".
3. Confirm the write: `src/state.rs:929-943` mutates only the single entry handed to it, and neither `Update…Lifecycle` handler touches the other level's map.
4. On a running emulator (support plan `business`), `PUT /v1/recommendations/{accountRecommendationArn}/lifecycle` with `lifecycleStage=resolved`, then `GET /v1/recommendations` and `GET /v1/organization-recommendations`: the two listings report different `lifecycleStage`, `lastUpdatedAt` and `resolvedAt` for the same check — a disagreement on members both shapes declare.
5. Observe `tests/all/organization_recommendation_lifecycle.rs:578-581` and `tests/all/organization_recommendation_accounts.rs:352-354` pin exactly that behaviour, so the doc, not the behaviour, is the thing that is wrong.
