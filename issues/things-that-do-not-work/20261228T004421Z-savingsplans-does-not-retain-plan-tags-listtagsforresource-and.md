Issue-Source: trace-sweep-divergence
Issue-Trace: savingsplans-queued-plan-delete-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: savingsplans-queued-plan-delete-lifecycle
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans|ListTagsForResource|2xx->2xx|$.tags.aws:tag:domain
Issue-Key: savingsplans|DescribeSavingsPlans|2xx->2xx|$.savingsPlans[*]
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: 8fd93a0940558574b5e745ba7be5a8412c35d800

# savingsplans does not retain plan tags: ListTagsForResource and DescribeSavingsPlans report none

> _Note: this issue was identified against the code base at commit `8fd93a0940558574b5e745ba7be5a8412c35d800`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
A Savings Plan's tags are accepted by the write path (CreateSavingsPlan `tags` / TagResource both answer 200) but never come back out: every reader of the plan reports an empty tag set. Two replayed clusters in one fixture show the same fault through two operations.

Cause 1 of 2: ListTagsForResource returns no tags for a plan that carries them (fixture savingsplans-queued-plan-delete-lifecycle, step task#5; the same cluster also covers step task#7).
  AWS: ListTagsForResource answers 200 with `tags`, the TagMap the resource currently carries, keyed exactly as it was written. Smithy: ListTagsForResource.input resourceArn (SavingsPlanArn, required, pattern ^arn:aws:[a-z]+:([a-z]{2}-[a-z]+-\d{1}|):(\d{12}):savingsplan\/...), output tags -> TagMap; errors InternalServerException(500)/ResourceNotFoundException(404)/ValidationException(400). The recording shows the plan's tag map containing one entry whose key is the key the request wrote and whose value is the value it wrote (recorded instance: key 'aws:tag:domain', value 'prod' — the key/value pair is request data filling the template, the requirement is that whatever key was written is returned).
  Emulator: 200, but `$.tags` has no entry for the written key at all — detail "$.tags.aws:tag:domain: missing (expected 'prod', got None)". The tag map is served empty.
  Why: a client that tags a plan and then reads its tags back (cost-allocation tooling, a tag-based resource selector, a Terraform/CDK refresh that diffs tags) sees the tag it just wrote as absent, so it either reports drift forever or re-writes the tag on every reconcile. Tag-driven filtering against this emulator can never match anything.
  Fix: the tag WRITE path, i.e. whichever handler accepted the tag must persist it onto SavingsPlanRecord.tags — services/service-com-amazonaws-savingsplans-awssavingsplan/src/ops/create_savings_plan.rs (the `tags` it hands to crate::state::purchase) and src/ops/tag_resource.rs (SavingsPlanRecord::merge_tags). Hypothesis: both readers return the record's tags verbatim (src/ops/list_tags_for_resource.rs:163-165 clones plan.tags; DescribeSavingsPlans projects the same field), so the record itself is empty by the time the plan is read — either the write landed on a different record than the one looked up by ARN, or it was dropped before reaching the store.
  Traces: savingsplans-queued-plan-delete-lifecycle#task#5 (representative), savingsplans-queued-plan-delete-lifecycle#task#7.

Cause 2 of 2: DescribeSavingsPlans reports `tags: {}` for the same tagged plan (fixture savingsplans-queued-plan-delete-lifecycle, step task#11).
  AWS: DescribeSavingsPlans answers 200 with `savingsPlans`, each SavingsPlan carrying its `tags` TagMap. Smithy: DescribeSavingsPlans output savingsPlans -> SavingsPlanList; errors InternalServerException(500)/ValidationException(400). The recorded savingsPlans[0] carries the same tag map the resource was written with.
  Emulator: 200 with savingsPlans[0] present and otherwise shaped correctly (same savingsPlanId, savingsPlanArn, state 'queued-deleted', commitment, upfrontPaymentAmount, termDurationInSeconds), but `tags` serialized as the empty map `{}` where the recording has the written tag entry.
  Why: DescribeSavingsPlans is the bulk read clients use to inventory plans; with tags blank, any consumer that groups or allocates cost by tag sees every plan as untagged, and a client cannot distinguish "plan has no tags" from "tags lost".
  Fix: same component as Cause 1 — the tag write path into SavingsPlanRecord.tags; the describe projection itself only copies that field (src/ops/describe_savings_plans.rs, `project(plan, now)`).
  Traces: savingsplans-queued-plan-delete-lifecycle#task#11.

Scope note: the same recorded savingsPlans[0] also differs in `start` / `end` / `returnableUntil`, and those are NOT claimed here — they are derived from the replay clock (state.rs computes start from the request's purchaseTime and end/returnableUntil from it), so they legitimately differ between the recording run and the replay run. The defect filed is the tag map only. No open issue covers savingsplans tagging (list_existing_issues 'savingsplans' returned none).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):
- savingsplans-queued-plan-delete-lifecycle#task#5, ListTagsForResource, verdict mismatch, expected_status 200 / actual_status 200, detail: "$.tags.aws:tag:domain: missing (expected 'prod', got None)"; affected also savingsplans-queued-plan-delete-lifecycle#task#7 (affected_count 2); divergence_key service=savingsplans|ListTagsForResource|status=200->200|keys=$.tags.aws:tag:domain.
- savingsplans-queued-plan-delete-lifecycle#task#11, DescribeSavingsPlans, verdict mismatch, expected_status 200 / actual_status 200, detail: "$.savingsPlans[0]: missing (expected {... 'tags': {'aws:tag:domain': 'prod'} ...}, got {... 'tags': {} ...})"; divergence_key service=savingsplans|DescribeSavingsPlans|status=200->200|keys=$.savingsPlans[0].
Expected (AWS): tags map contains the written key/value. Actual (emulator): tags absent / empty map. Status and error code match; only the body's tag map diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture savingsplans-queued-plan-delete-lifecycle from trace set simparity-wire-aws-v1.
2. Independently: POST /CreateSavingsPlan with a valid savingsPlanOfferingId, a commitment and tags {"<key>": "<value>"} (or POST /TagResource with the returned plan's ARN and that tag map) — both answer 200.
3. POST /ListTagsForResource with that plan's ARN (step task#5): AWS returns {"tags": {"<key>": "<value>"}}; the emulator returns a tag map with no such entry.
4. POST /DescribeSavingsPlans selecting that plan (step task#11): AWS returns savingsPlans[0].tags containing the entry; the emulator returns "tags": {}.
