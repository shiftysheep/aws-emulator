Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# recommendation_summary's census claims OrganizationRecommendation declares every member of RecommendationSummary "over the same target" — the model drops statusReason and retargets arn, and two handlers of this crate say so

_Filed: 2026-12-29T16:37:13Z_
_Operation: GetRecommendation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::recommendation_summary` is the crate's ONE projection of a stored recommendation, and its doc states the census that justifies the other three views being "this projection destructured by name": every member of `RecommendationSummary` is said to be declared, under the same name AND over the same target, on `Recommendation`, on `OrganizationRecommendation`, and — with `statusReason` alone excepted — on `OrganizationRecommendationSummary`.

Two parts of that sentence are false, and the crate's own handlers contradict it:

1. `OrganizationRecommendation` does NOT declare `statusReason` either. The exception the census grants only to `OrganizationRecommendationSummary` applies to BOTH organization shapes: `get_organization_recommendation.rs` drops it and its doc says so in as many words, and the `OrganizationRecommendation { .. }` literal under that doc has no `status_reason` field at all.
2. `arn` is NOT declared "over the same target": `RecommendationSummary$arn` targets `AccountRecommendationArn` while both organization shapes target `OrganizationRecommendationArn` — a different shape with a different `@pattern` (`:::organization-recommendation/…` vs `::\d{12}:recommendation/…`). The crate relies on that difference elsewhere (`organization_resource_summary` replaces `recommendationArn` precisely because "the member account's own recommendation ARN does not satisfy it", state.rs:1239-1243).

Nothing on the wire is wrong today — the handlers do the right thing — but the census is the stated reason each view may be built by destructuring the shared projection, so a maintainer trusting it would conclude the organization view reports `statusReason` and carries an account ARN.

## Evidence

The census, in the crate's one home for the shared projection — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1078-1083:
```
/// `RecommendationSummary`'s member set is the shared one: every member of it is
/// declared, under the same name and over the same target, on `Recommendation`,
/// on `OrganizationRecommendation` and (all but `statusReason`) on
/// `OrganizationRecommendationSummary`, so each of the other three views is this
/// projection destructured by name, …
```

The handler that builds `OrganizationRecommendation` says the opposite — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/get_organization_recommendation.rs:102-103:
```
/// … `statusReason`, the one member
/// of the shared projection this shape does not model, is dropped.
```
and the code under it drops it: `status_reason: _,` (get_organization_recommendation.rs:127), with no `status_reason` member in the `OrganizationRecommendation { … }` literal (lines 143-165).

The model agrees with the handler, not with the census: `smithy_query(query="shape", shape="OrganizationRecommendation")` lists `id, type, checkArn, status, lifecycleStage, pillars, source, awsServices, name, resourcesAggregates, pillarSpecificAggregates, createdAt, lastUpdatedAt, arn, description, createdBy, updatedOnBehalfOf, updatedOnBehalfOfJobTitle, updateReason, updateReasonCode, resolvedAt` — no `statusReason` — while `Recommendation` does carry `"statusReason": {"target": "StatusReason", "type": "enum"}`. The same query shows the target divergence the sentence denies: `RecommendationSummary$arn` → `"target": "AccountRecommendationArn"`, `OrganizationRecommendation$arn` → `"target": "OrganizationRecommendationArn"`.

The sibling organization view words the same exception the census omits — list_organization_recommendations.rs:131-133: "`statusReason`, the one member of the shared projection this shape does not model, is dropped."

Test coverage: tests/all/organization_recommendation_read.rs and tests/all/shared_classification_scope.rs drive the organization reads; no test asserts the census sentence, which is why the two statements can disagree.

## Steps to Reproduce

1. Read services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1078-1083 — the census says every member of `RecommendationSummary` is declared under the same name and over the same target on `OrganizationRecommendation`, excepting `statusReason` only on `OrganizationRecommendationSummary`.
2. Run smithy_query(query="shape", shape="OrganizationRecommendation") and note there is no `statusReason` member, and that `arn` targets `OrganizationRecommendationArn` rather than `RecommendationSummary$arn`'s `AccountRecommendationArn`.
3. Read src/ops/get_organization_recommendation.rs:102-103 and 127 — the handler's own doc calls `statusReason` "the one member of the shared projection this shape does not model" and drops it.
4. Observe the two statements cannot both be true.
