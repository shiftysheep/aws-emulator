Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-filter-lifecycle-on-imported-items
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-filter-lifecycle-on-imported-items personalize-campaign-and-batch-jobs-nonexistent-solution
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|DescribeFilter|4xx->2xx|$
Issue-Key: personalize|DescribeFilter|4xx->2xx|$.__type
Issue-Key: personalize|DescribeFilter|4xx->2xx|$.message
Issue-Key: personalize|DescribeFilter|4xx->2xx|status
Issue-Key: personalize|CreateCampaign|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 7425ff8204b29104ac7673b29b77b6268177398b

# Personalize not-found reporting: generic missing-resource text and a deleted filter that still describes as ACTIVE

> _Note: this issue was identified against the code base at commit `7425ff8204b29104ac7673b29b77b6268177398b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFilter

## Description
Two net-new divergences in how the Personalize emulator reports a resource that does not exist: a deleted filter is never reported as gone, and the not-found sentence for a missing solution is a generic Resource-Arn template instead of AWS's per-resource wording. Both live in the same place — the crate's missing-resource/ResourceNotFoundException reporting — which is why they are filed together. 2 causes; both must be closed.

Cause 1 of 2: DescribeFilter on a deleted filter answers 200 with the live filter (fixture personalize-filter-lifecycle-on-imported-items, step task#18, operation DescribeFilter).
AWS: Smithy: DescribeFilter errors InvalidInputException (400) and ResourceNotFoundException (404); DeleteFilter removes the filter. Once DeleteFilter has been accepted, DescribeFilter on that filterArn stops returning the resource and fails with ResourceNotFoundException. Recorded behavior: status 400 with body {"__type": "ResourceNotFoundException", "message": "The given filter does not exist: <filterArn>"} — the fixed text is 'The given filter does not exist: ', and the only variable part is the filter ARN taken verbatim from the request's filterArn member. (Recorded status is 400, not the modelled 404; the recording is the requirement for the wire status here.)
Emulator: keeps answering 200 with the full filter object — name, filterArn, datasetGroupArn, filterExpression and status 'ACTIVE' — for the whole poll window. The replay polled for a ResourceNotFoundException for 13 attempts over the 60s cap and never saw one: "poll: error code None not in ['ResourceNotFoundException'] after 13 attempt(s)".
Why: a client that deletes a filter and waits for the delete to become visible never observes completion. Any teardown loop that polls DescribeFilter until ResourceNotFoundException spins until its own timeout, and a client that re-creates a filter with the same name sees a stale ACTIVE resource it believes it removed. Worse, the deleted filter stays referenceable, so a later campaign or batch job can attach a filter AWS would have refused.
Fix: the DeleteFilter handler and the filter state it mutates — the delete must remove (or tombstone) the filter from the store — plus the DescribeFilter handler's lookup, which must raise ResourceNotFoundException with the message above when the ARN resolves to nothing.
Traces: personalize-filter-lifecycle-on-imported-items#task#18.

Cause 2 of 2: CreateCampaign against a nonexistent solution refuses with a generic Resource-Arn sentence (fixture personalize-campaign-and-batch-jobs-nonexistent-solution, step task#1, operation CreateCampaign).
AWS: Smithy: CreateCampaign.solutionVersionArn is @required, target Arn, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$; modelled errors include ResourceNotFoundException. Recorded behavior: status 400 with message "The given solution does not exist: <solutionArn>" — the fixed text is 'The given solution does not exist: ', and the one variable part is the ARN echoed from the request's solutionVersionArn member. AWS names the resource KIND that was not found ('solution'), which is what lets a client tell a missing solution from a missing dataset group or campaign.
Emulator: returns the correct status 400 but the message "Resource Arn <arn> does not exist." — a single generic template applied to every resource kind, with different fixed text and a different word order from AWS's sentence.
Why: clients and SDK-level error handling that key on the not-found sentence to distinguish which referenced resource was missing cannot do so; every missing-resource failure reads identically, and log/alert matching written against AWS's wording never fires.
Fix: the CreateCampaign handler's solution-version resolution (and the shared missing-resource message helper it calls) must emit the per-resource-kind sentence rather than one generic Resource-Arn template.
Traces: personalize-campaign-and-batch-jobs-nonexistent-solution#task#1.

Neither cause is covered by an existing open issue. The open issues 20261211T043701Z-personalize-read-responses-serve-recipe-catalog-data-and.md, 20261215T002133Z-personalize-tag-and-solution-version-reads-serve-pre.md and 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md own the other replay divergences in this corpus (recipe catalog data, pre-mutation tag reads, response value shapes) and are unrelated to missing-resource reporting; 20261217T043504Z (DeleteCampaign stub) concerns a different operation.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 441 steps, 380 passed).

Cause 1 — fixture personalize-filter-lifecycle-on-imported-items, step task#18, DescribeFilter:
  expected_status 400, actual_status 200
  expected body: {"__type": "ResourceNotFoundException", "message": "The given filter does not exist: arn:aws:personalize:us-west-2:000000000000:filter/<filterName>"}
  actual body:   {"filter": {"name": "<filterName>", "filterArn": "arn:aws:personalize:...:filter/<filterName>", "creationDateTime": <ts>, "lastUpdatedDateTime": <ts>, "datasetGroupArn": "arn:aws:personalize:...:dataset-group/<dgName>", "filterExpression": "INCLUDE ItemID WHERE Items.GENRE IN (\"drama\")", "status": "ACTIVE"}}
  detail: "$.__type: missing (expected 'ResourceNotFoundException', got None)"; "$.message: missing"; "poll: error code None not in ['ResourceNotFoundException'] after 13 attempt(s)" / "poll capped at 60s"
  (ARNs, names and timestamps above are placeholders for the recorded run's values; the requirement is the status, the __type and the message template.)

Cause 2 — fixture personalize-campaign-and-batch-jobs-nonexistent-solution, step task#1, CreateCampaign:
  expected_status 400, actual_status 400 (status agrees)
  detail: "$.message: value_mismatch (expected 'The given solution does not exist: <solutionArn>', got 'Resource Arn <solutionArn> does not exist.')"
  Fixed text expected: 'The given solution does not exist: '; variable part: the solutionVersionArn from the request. Emulator fixed text: 'Resource Arn ' + ARN + ' does not exist.'

## Steps to Reproduce
Cause 1: replay fixture personalize-filter-lifecycle-on-imported-items and stop at step task#18. The fixture creates a dataset group, imports interactions/items, creates filter <name>, calls DeleteFilter on its ARN, then polls DescribeFilter with that same filterArn expecting ResourceNotFoundException. Observe that the emulator answers 200 with the filter still reported status ACTIVE for every poll attempt until the 60s cap.

Cause 2: replay fixture personalize-campaign-and-batch-jobs-nonexistent-solution, step task#1. Call CreateCampaign with a name and a solutionVersionArn that is syntactically valid but names a solution that was never created. Observe the 400 body carries message 'Resource Arn <arn> does not exist.' instead of 'The given solution does not exist: <arn>'.
