Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-telemetry-pipeline-workflow
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-telemetry-pipeline-workflow
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.aws:tag:domain
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 7f50fbaee83519a1af3ccbc5d738c97d2209a9dc

# ListTagsForResource omits the aws:-prefixed tag a telemetry pipeline holds

> _Note: this issue was identified against the code base at commit `7f50fbaee83519a1af3ccbc5d738c97d2209a9dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
A tag read of a telemetry pipeline answers 200 with a tag map that is MISSING a key the resource holds: the key `aws:tag:domain`. The same resource is read twice in the fixture — once before the pipeline update and once after — and both reads omit the same entry, so this is not a transient of the update: the entry is not in the emulator's record for that resource at all.

1 cause, on observabilityadmin.

Cause 1 of 1 - ListTagsForResource does not report a tag key carrying the reserved `aws:` prefix. Fixture observabilityadmin-telemetry-pipeline-workflow, step task#7 (and the same resource again at step task#10).

AWS: Smithy (services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json): ListTagsForResource -> output member `Tags` (target TagMapOutput, **required**), documented as "The list of tags associated with the telemetry rule resource"; TagMapOutput is an UNCONSTRAINED map String->String, so a read reports exactly the keys and values the addressed resource holds, verbatim — nothing in the model lets a key be filtered, renamed or hidden on the way out. The writable key shape `TagKey` is length 1..128 with pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`, whose character class INCLUDES `:`, so `aws:tag:domain` is a well-formed key of this API and not something the service may reject or silently discard. The recorded response is HTTP 200 whose JSON body's `Tags` member carries that key with the value the resource was given. Requirement shape of the answer: the status 200, the required `Tags` member, and one entry per tag the resource holds — the KEY text is fixed by whatever write placed it (`aws:tag:domain` here) and the VALUE is the one taken from the request or from service state (the string `prod` is this recording's value filling that slot, not part of the contract).

Emulator: answers HTTP 200 but with a `Tags` map that has no such entry. Replay reports, identically at both reads of the resource: `$.Tags.aws:tag:domain: missing (expected 'prod', got None)` (fixture observabilityadmin-telemetry-pipeline-workflow, steps task#7 and task#10; divergence_key service=observabilityadmin|ListTagsForResource|status=200->200|keys=$.Tags.aws:tag:domain). Every other asserted field of both responses matches, so the status, the body shape and the presence of `Tags` are right and only the entry is absent.

Why: tags are the handle clients use for cost allocation, policy and resource discovery, and an `aws:`-prefixed key is how AWS-side system/propagated tagging is observed. A client that lists a resource's tags to decide whether it is in scope (or that round-trips a tag set it just wrote) reads back a SMALLER map than AWS returns, so a scope check keyed on that entry silently evaluates to "not tagged": a test that passes against AWS inverts here, and any logic that re-writes the map it read back loses the entry permanently.

Fix: the pipeline's tag STATE and the write path that fills it, not the read handler. `src/ops/list_tags_for_resource.rs` only calls `store.resource_tags(&region, &input.resource_arn, now)` and serializes the map it is handed, and `src/state/tagging.rs::resource_tags` copies the record's own `tags` map through `reported_tag_map` without filtering, so the entry is absent from the stored record rather than dropped at serialization — the defect belongs to whichever write placed the resource's tags (the pipeline create's `tags: input.tags.unwrap_or_default().into_iter().collect()` and `state/tagging.rs::tag_resource`), which must preserve EVERY modeled tag key byte-for-byte. Hypothesis: the key is lost because it carries the reserved `aws:` prefix or its colons; the model's TagKey pattern admits both, so no write on this service may filter, rewrite or normalize such a key.

Traces: observabilityadmin-telemetry-pipeline-workflow#task#7, observabilityadmin-telemetry-pipeline-workflow#task#10.

Not covered by the open observabilityadmin issues: 20261105T122721Z-observabilityadmin-telemetry-pipeline-writes-admit-unauthorized-requests-instead-of.md and 20261217T091144Z-observabilityadmin-starttelemetrypipelinerefresh-admits-an-unauthorized-request-and-answers-404.md are both about the front-door 401 refusal for pipeline writes (status/error-code divergences on authenticated-vs-unauthenticated dispatch), and 20261209T124555Z-cloudformation-observabilityadmin-cloudformation-does-not-register-aws-observabilityadmin-s3tableintegration-so.md is about a CloudFormation resource type. None concerns the content of a tag listing.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 83 steps, 78 passed, 5 mismatched, score 94.0%).

Divergence cluster (owned_by: none, stub_path: none - net-new):
  fixture_id: observabilityadmin-telemetry-pipeline-workflow
  step_key:   task#7
  affected:   observabilityadmin-telemetry-pipeline-workflow#task#7, observabilityadmin-telemetry-pipeline-workflow#task#10 (affected_count 2)
  service:    observabilityadmin
  operation:  ListTagsForResource
  verdict:    mismatch
  expected_status 200, actual_status 200
  detail: $.Tags.aws:tag:domain: missing (expected 'prod', got None)
  divergence_key: service=observabilityadmin|ListTagsForResource|status=200->200|keys=$.Tags.aws:tag:domain

Expected (recording): 200, body member Tags contains the entry keyed `aws:tag:domain`.
Actual (emulator):    200, body member Tags present but carries no `aws:tag:domain` entry.

Model evidence (smithy_query, model_path services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json):
  ListTagsForResource: input ResourceARN (ResourceArn, required, len 1..1011, pattern ^arn:aws...); output Tags (TagMapOutput, required); http POST /ListTagsForResource, success 200; errors AccessDenied 400, InternalServer 500, ResourceNotFound 404, TooManyRequests 429, Validation 400.
  TagMapOutput: map String -> String, no constraints (no key filter of any kind).
  TagKey: string, len 1..128, pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ - ':' is inside the class, so `aws:tag:domain` is a legal key.

Code evidence:
  services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/list_tags_for_resource.rs:168-173 - the handler returns `store.resource_tags(...)` unchanged.
  services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/state/tagging.rs:265-269 (`reported_tag_map`) and :280-313 (`resource_tags`) - the read copies the record's tag map entry for entry, with no key filtering, so the key is missing from the stored record.
  services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/create_telemetry_pipeline.rs:275 and src/state/tagging.rs:377-413 (`tag_resource`) - the two writes that fill that map.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture observabilityadmin-telemetry-pipeline-workflow and stop at step task#7 (ListTagsForResource on the telemetry pipeline the fixture created).
3. Compare the 200 response body's `Tags` map against the recording: the recorded map carries the key `aws:tag:domain` and the emulator's does not.
4. Continue to step task#10 (the second ListTagsForResource on the same resource) and observe the identical omission, confirming the entry is absent from the stored record rather than disturbed by the intervening UpdateTelemetryPipeline at task#8.
5. Equivalently: create a telemetry pipeline (or TagResource one) with a tag key carrying the reserved `aws:` prefix, e.g. `aws:tag:domain`, then call ListTagsForResource on its ARN - the key is not reported back.
