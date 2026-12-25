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
Issue-Commit: 848bc84cb02f2fafda735aa170f31756d9b32d7d

# savingsplans drops a plan's tags: ListTagsForResource and DescribeSavingsPlans report none

> _Note: this issue was identified against the code base at commit `848bc84cb02f2fafda735aa170f31756d9b32d7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
TWO causes, both of the same defect seen from the two read paths for a Savings Plan's tags: the tags the recorded lifecycle holds against the plan are not in the emulator's store by the time either operation reports them. Both must be closed before submitting. (The open issue 20261220T161053Z-savingsplans-describesavingsplanrates-serves-a-rate-card-whose-platform.md is a DIFFERENT divergence — the DescribeSavingsPlanRates rate card — and does not cover tags.)

=== Cause 1 of 2: ListTagsForResource omits the plan's tag (fixture savingsplans-queued-plan-delete-lifecycle, step task#5; also task#7) ===
AWS: Smithy: ListTagsForResource, POST /ListTagsForResource, success 200; output member `tags` targets `TagMap` (key `TagKey` -> string, value `TagValue` -> string, NO length/pattern constraint declared on either), documented "Information about the tags."; errors InternalServerException(500) / ResourceNotFoundException(404) / ValidationException(400). The tags a plan carries are written by `TagResource` (input `tags`, required `TagMap`, "One or more tags. For example, { \"tags\": {\"key1\":\"value1\", \"key2\":\"value2\"} }") and by `CreateSavingsPlan` (input `tags`, optional `TagMap`). AWS reports back EVERY tag key the resource holds, including a key in the reserved `aws:`-prefixed namespace, which is what the recording shows: 200 with `tags` containing the key `aws:tag:domain` -> `prod`. Recorded behavior only for the key's spelling — the model constrains neither key nor value.
Emulator: 200, but the returned tag map does not contain that key at all: "$.tags.aws:tag:domain: missing (expected 'prod', got None)". The second read of the same plan in the same fixture (task#7) is identical. The fixed part of the requirement is the status (200) and the member name (`tags`); the variable part is the key/value pair itself, which comes from the request that tagged the plan (or from the `tags` the purchase carried) and from the emulator's own state — here key `aws:tag:domain`, value `prod`.
Why: a client that tags a plan — or purchases it with tags — and reads the tags back gets an empty/short map. Cost-allocation, tag-policy and inventory code treats the plan as untagged; a reconcile loop that tags-then-verifies never converges and re-tags forever, and any tag-driven filtering silently selects nothing.
Fix: the tag persistence path of services/service-com-amazonaws-savingsplans-awssavingsplan — `state.rs` `SavingsPlanRecord::tags` and the two writers into it (`CreateSavingsPlan`'s `tags` -> `state::purchase(..., tags)`, and `TagResource` -> `SavingsPlanRecord::merge_tags`). `ops/list_tags_for_resource.rs` only copies `plan.tags` into the response, so the record it reads is already tagless. Hypothesis: the tag-carrying request of this lifecycle never reaches the stored record (a key containing `:` / the reserved `aws:` prefix being dropped on the way in, or a create-with-tags whose idempotent replay resolves to a record built without them) — the handlers themselves look correct, so the defect is upstream of the read.
Traces: savingsplans-queued-plan-delete-lifecycle#task#5 (representative), savingsplans-queued-plan-delete-lifecycle#task#7.

=== Cause 2 of 2: DescribeSavingsPlans reports the plan with tags: {} (fixture savingsplans-queued-plan-delete-lifecycle, step task#11) ===
AWS: Smithy: DescribeSavingsPlans, POST /DescribeSavingsPlans, success 200, output `savingsPlans` targets `SavingsPlanList` of `SavingsPlan`; `SavingsPlan.tags` targets `TagMap`, documented "One or more tags." So the same tag set ListTagsForResource reports is also carried inline on each described plan. Recorded response: 200 with `savingsPlans[0]` for the queued-deleted plan carrying `"tags": {"aws:tag:domain": "prod"}`.
Emulator: 200 and the SAME plan (identical `savingsPlanId`, `savingsPlanArn`, `offeringId`, `state: queued-deleted`, `commitment`, `upfrontPaymentAmount`, `termDurationInSeconds`), but `"tags": {}` — the member is serialized as an empty map instead of the plan's tag set.
NOT part of this finding: the same element's `start`, `end` and `returnableUntil` also differ (recorded 2026-09-08T01:10:49.000Z / 2027-09-08T01:10:48.000Z / 2026-09-15T01:10:49.000Z vs the replay's 2027-04-04T23:30:31.000Z / 2028-04-03T23:30:30.000Z / 2027-04-11T23:30:31.000Z). Those are the run's own wall clock, not a requirement, and the structural rules they must satisfy (`end` = `start` + `termDurationInSeconds` - 1s, `returnableUntil` = `start` + 7 days, fixed-width millisecond RFC-3339 in UTC) hold in both. Only the empty `tags` is the defect.
Why: a client that enumerates plans to attribute cost by tag, or that reads `SavingsPlan.tags` instead of calling ListTagsForResource, sees every plan as untagged — so grouping, chargeback and tag-based policy checks over the plan list all come out empty, with no error to signal it.
Fix: same component as cause 1 — the plan record's `tags` in services/service-com-amazonaws-savingsplans-awssavingsplan `state.rs`; `ops/describe_savings_plans.rs` serializes `plan.tags` faithfully, so fixing the write path fixes this read too. Verify BOTH read paths after the fix, since each is its own recorded step.
Traces: savingsplans-queued-plan-delete-lifecycle#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 (6 fixtures, 27 steps, 23 passed, 4 mismatched, score 85.2%).

Cause 1 — savingsplans / ListTagsForResource, fixture savingsplans-queued-plan-delete-lifecycle step task#5 (cluster also covers task#7), verdict mismatch, expected_status 200, actual_status 200:
  expected: tags = {"aws:tag:domain": "prod"}
  actual:   key absent — detail "$.tags.aws:tag:domain: missing (expected 'prod', got None)"
  divergence_key: service=savingsplans|ListTagsForResource|status=200->200|keys=$.tags.aws:tag:domain

Cause 2 — savingsplans / DescribeSavingsPlans, fixture savingsplans-queued-plan-delete-lifecycle step task#11, verdict mismatch, expected_status 200, actual_status 200:
  expected savingsPlans[0].tags: {"aws:tag:domain": "prod"}
  actual   savingsPlans[0].tags: {}
  (same savingsPlanId 644651c3-414a-4514-a5da-8cbf5542f44b, same savingsPlanArn arn:aws:savingsplans::000000000000:savingsplan/644651c3-414a-4514-a5da-8cbf5542f44b, same state "queued-deleted", same offeringId 02b1840e-a70d-4c30-8cb8-9d08ae3d5b6f; the differing start/end/returnableUntil are the run's own clock and are excluded from this finding)
  divergence_key: service=savingsplans|DescribeSavingsPlans|status=200->200|keys=$.savingsPlans[0]

Source read while grounding this: services/service-com-amazonaws-savingsplans-awssavingsplan/src/ops/list_tags_for_resource.rs:163-165 (returns plan.tags verbatim), src/ops/tag_resource.rs:176 (merge_tags), src/ops/create_savings_plan.rs:191-204,366-379 (tags parsed, checked and handed to state::purchase), src/state.rs:2192-2209 (merge_tags), src/state.rs:2556-2611 (purchase stores tags), src/state.rs:744-770 (check_tags — no key-prefix filtering). No handler clears tags, so the record is already tagless when either read runs.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture savingsplans-queued-plan-delete-lifecycle up to step task#5: the ListTagsForResource call on the plan's ARN answers 200 with a tag map that is missing the key the recording returns (`aws:tag:domain` -> `prod`). Step task#7 repeats it.
3. Continue the same fixture to step task#11: DescribeSavingsPlans answers 200 and the queued-deleted plan element carries "tags": {} instead of the recorded tag set.
4. Equivalent by hand: CreateSavingsPlan (or TagResource) with tags {"aws:tag:domain":"prod"} on a plan, then ListTagsForResource on its ARN and DescribeSavingsPlans for its id — both report no tags.
