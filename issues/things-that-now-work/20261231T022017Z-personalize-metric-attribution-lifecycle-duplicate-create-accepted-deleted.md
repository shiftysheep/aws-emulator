Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-metric-attribution-lifecycle
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-metric-attribution-lifecycle metric-attribution-add-metrics-count-bound personalize-metric-attribution-update-swaps-metrics
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|CreateMetricAttribution|4xx->2xx|$.__type
Issue-Key: personalize|CreateMetricAttribution|4xx->2xx|$.message
Issue-Key: personalize|CreateMetricAttribution|4xx->2xx|status
Issue-Key: personalize|DescribeMetricAttribution|4xx->2xx|$
Issue-Key: personalize|DescribeMetricAttribution|4xx->2xx|$.__type
Issue-Key: personalize|DescribeMetricAttribution|4xx->2xx|$.message
Issue-Key: personalize|DescribeMetricAttribution|4xx->2xx|status
Issue-Key: personalize|ListMetricAttributions|2xx->2xx|$.metricAttributions[*]
Issue-Key: personalize|DescribeMetricAttribution|2xx->2xx|$.metricAttribution.publishEventsMetricToS3
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 77a662d4a18baaba46c8b6f852c4af83ee32f7fc

# Personalize metric attribution lifecycle: duplicate create accepted, deleted attribution still served, publishEventsMetricToS3 omitted

> _Note: this issue was identified against the code base at commit `77a662d4a18baaba46c8b6f852c4af83ee32f7fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMetricAttribution

## Description
The emulator does not keep a dataset group's metric attribution as a uniquely-keyed, deletable resource, and it drops one field of the described resource. FOUR causes, all on personalize, all to be closed before submitting.

Cause 1 of 4 — CreateMetricAttribution accepts a second metric attribution for a dataset group that already has one.
AWS: a dataset group holds at most one metric attribution, so a CreateMetricAttribution naming a dataset group that already has one is refused, not created. Recorded response: HTTP 400 with `__type` `ResourceAlreadyExistsException` and message `Metric Attribution already exists for dataset group: <datasetGroupArn>`. Fixed text is `Metric Attribution already exists for dataset group: `; the only variable part is the dataset group ARN, taken verbatim from the request's `datasetGroupArn`. (Smithy: CreateMetricAttribution declares ResourceAlreadyExistsException among its errors; the shape carries @httpError 403, but the recorded wire status for this refusal is 400, so 400 is the requirement here. CreateMetricAttribution.datasetGroupArn is @required.)
Emulator: returns HTTP 200 and a second metricAttributionArn — no `__type`, no message — so the dataset group ends up with two ACTIVE attributions.
Why: a client that uses the ResourceAlreadyExistsException to decide between create and update instead creates a duplicate, and every later Describe/List/Update against that dataset group is ambiguous about which attribution it addresses.
Fix: the CreateMetricAttribution handler — add the per-dataset-group uniqueness check before inserting into state and raise ResourceAlreadyExistsException with the message above.
Traces: personalize-metric-attribution-lifecycle#task#12.

Cause 2 of 4 — a deleted metric attribution is still described as ACTIVE.
AWS: after DeleteMetricAttribution succeeds, DescribeMetricAttribution on that ARN is refused. Recorded response: HTTP 400 with `__type` `ResourceNotFoundException` and message `The given metric attribution does not exist: <metricAttributionArn>`. Fixed text is `The given metric attribution does not exist: `; the only variable part is the ARN echoed from the request's `metricAttributionArn`. (Smithy: DescribeMetricAttribution declares ResourceNotFoundException; DeleteMetricAttribution is @idempotent with an empty output, i.e. the resource is gone on success.)
Emulator: keeps returning HTTP 200 with the full metricAttribution body (status ACTIVE) for the whole 180s poll window — 37 attempts, never a ResourceNotFoundException.
Why: a delete appears to succeed but nothing is removed, so a client that polls for the resource to disappear hangs, and cleanup/re-create flows see the stale resource forever.
Fix: the DeleteMetricAttribution handler must remove the attribution from state, and DescribeMetricAttribution must raise ResourceNotFoundException for an ARN not in state. Related open issue `20261230T191846Z-personalize-deletemetricattribution-stub.md` (DeleteMetricAttribution unimplemented scaffold stub) names the missing handler, but it does not carry this replay key and does not cover the Describe/List read paths below, so this cause is filed here.
Traces: personalize-metric-attribution-lifecycle#task#14.

Cause 3 of 4 — ListMetricAttributions still lists the deleted attributions.
AWS: after the dataset group's metric attributions are deleted, ListMetricAttributions returns an empty `metricAttributions` list (HTTP 200). (Smithy: ListMetricAttributions output `metricAttributions` is a list with @length min 0, so empty is the modeled shape of "none left".)
Emulator: returns HTTP 200 with two extra MetricAttributionSummary entries — the deleted attributions, still status ACTIVE.
Why: a client enumerating a dataset group's attributions after cleanup sees resources that no longer exist, and a create-if-absent flow keyed off the listing never re-creates.
Fix: the same state removal as Cause 2, plus the ListMetricAttributions handler reading from the post-delete state.
Traces: personalize-metric-attribution-lifecycle#task#15.

Cause 4 of 4 — DescribeMetricAttribution omits `publishEventsMetricToS3`.
AWS: recorded behavior only (the on-disk Smithy MetricAttribution shape lists only name/metricAttributionArn/datasetGroupArn/metricsOutputConfig/status/creationDateTime/lastUpdatedDateTime/failureReason, so the model says nothing about this member). The recording shows DescribeMetricAttribution returning `metricAttribution.publishEventsMetricToS3` as a boolean, `false` for an attribution created without S3 event publishing — i.e. the member is always present, defaulting to false.
Emulator: omits the member entirely (HTTP 200, field missing/None).
Why: a client that reads the flag to decide whether attribution events are being published to S3 gets a null instead of a boolean and either faults on deserialization or mis-reports the configuration.
Fix: the DescribeMetricAttribution serializer / the MetricAttribution output shape — emit `publishEventsMetricToS3`, defaulting to false.
Traces: metric-attribution-add-metrics-count-bound#task#11; also personalize-metric-attribution-lifecycle#task#9 and personalize-metric-attribution-update-swaps-metrics#task#11.

## Evidence
Cause 1 (personalize-metric-attribution-lifecycle#task#12, CreateMetricAttribution):
  expected: HTTP 400, $.__type = 'ResourceAlreadyExistsException', $.message = 'Metric Attribution already exists for dataset group: arn:aws:personalize:<region>:<account>:dataset-group/<name>'
  actual:   HTTP 200, $.__type missing, $.message missing (a second attribution created)

Cause 2 (personalize-metric-attribution-lifecycle#task#14, DescribeMetricAttribution after delete):
  expected: HTTP 400, $.__type = 'ResourceNotFoundException', $.message = 'The given metric attribution does not exist: <metricAttributionArn>'
  actual:   HTTP 200, $.metricAttribution = {name, metricAttributionArn, datasetGroupArn, metricsOutputConfig, status: 'ACTIVE', creationDateTime, lastUpdatedDateTime}; replay polled 37 times over the 180s cap and never saw ResourceNotFoundException

Cause 3 (personalize-metric-attribution-lifecycle#task#15, ListMetricAttributions after delete):
  expected: $.metricAttributions = [] (no entries)
  actual:   $.metricAttributions[0] and $.metricAttributions[1] present, both status 'ACTIVE' — the two deleted attributions

Cause 4 (metric-attribution-add-metrics-count-bound#task#11, DescribeMetricAttribution):
  expected: $.metricAttribution.publishEventsMetricToS3 = false
  actual:   member absent (None)
  same cluster: personalize-metric-attribution-lifecycle#task#9, personalize-metric-attribution-update-swaps-metrics#task#11

## Steps to Reproduce
1. Replay fixture `personalize-metric-attribution-lifecycle` against the emulator.
   - step task#12 issues CreateMetricAttribution for a dataset group that already has one -> expect 400 ResourceAlreadyExistsException, emulator answers 200 (Cause 1).
   - after the DeleteMetricAttribution step, step task#14 polls DescribeMetricAttribution on the deleted ARN -> expect 400 ResourceNotFoundException, emulator answers 200 ACTIVE for the whole poll window (Cause 2).
   - step task#15 calls ListMetricAttributions -> expect an empty list, emulator still returns both deleted attributions (Cause 3).
   - step task#9 calls DescribeMetricAttribution on a live attribution -> expect publishEventsMetricToS3=false, emulator omits it (Cause 4).
2. Replay fixture `metric-attribution-add-metrics-count-bound` step task#11 and fixture `personalize-metric-attribution-update-swaps-metrics` step task#11 for two more instances of Cause 4.
