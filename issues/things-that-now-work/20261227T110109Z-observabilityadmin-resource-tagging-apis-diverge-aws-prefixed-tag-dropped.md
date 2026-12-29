Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-telemetry-pipeline-workflow
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-telemetry-pipeline-workflow observabilityadmin-telemetry-rule-error-paths
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.aws:tag:domain
Issue-Key: observabilityadmin|TagResource|4xx->4xx|$.Message
Issue-Key: observabilityadmin|UntagResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 0c0c33399f29c436e92a987fb7821bf8951f6704

# Resource tagging APIs diverge: aws:-prefixed tag dropped and ResourceNotFoundException message wrong

> _Note: this issue was identified against the code base at commit `0c0c33399f29c436e92a987fb7821bf8951f6704`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
The observabilityadmin emulator's shared resource-tagging surface (ListTagsForResource / TagResource / UntagResource) diverges from AWS in three ways: it loses tag keys that carry an `aws:`-style prefix, and both tag-mutation operations answer ResourceNotFoundException with their own internal wording instead of the message AWS returns. This issue bundles 3 causes; all 3 must be closed.

Cause 1 of 3: ListTagsForResource does not return a tag whose key uses the reserved-looking `aws:` prefix (fixture observabilityadmin-telemetry-pipeline-workflow, step task#7; same cluster also covers task#10).
AWS: Smithy: ListTagsForResource output member `Tags` (@required, target TagMapOutput, map<String,String> with no key constraint); TagResource input `Tags` targets TagMapInput whose key shape TagKey has @length 1..128 and @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ — the pattern permits `:`, so a key of the form `aws:tag:<name>` is a well-formed tag key. Recorded behavior: after the workflow's tagging step, AWS's ListTagsForResource response returns that key with the value the request set (recording: key `aws:tag:domain` -> `prod`), on HTTP 200. AWS stores and echoes back every accepted key verbatim.
Emulator: answers 200 but the key is absent from `Tags` entirely ($.Tags.aws:tag:domain: missing, expected 'prod', got None). The other keys of the same map are returned, so the map is being filtered on key content rather than failing wholesale.
Why: a client that writes a tag and reads it back sees the write silently vanish — no error, just a short map. Tag-driven inventory, cost-allocation and policy code concludes the resource is untagged for that dimension, and a read-modify-write of the tag set permanently erases it.
Fix: belongs in the observabilityadmin tagging state/handler path shared by TagResource and ListTagsForResource — stop dropping (or special-casing) keys by prefix on store or on read; persist and return every key accepted at TagResource, matching the TagKey pattern as the only admission rule.
Traces: observabilityadmin-telemetry-pipeline-workflow#task#7 (also task#10).

Cause 2 of 3: TagResource on a non-existent telemetry rule returns the wrong ResourceNotFoundException message (fixture observabilityadmin-telemetry-rule-error-paths, step task#6).
AWS: Smithy: TagResource models error ResourceNotFoundException (client, httpError 404) with member `Message`; the shape doc is "The specified resource (such as a telemetry rule) could not be found." Recorded behavior: HTTP 404 with $.Message = "Resource <resource-arn> does not exist." The fixed text is "Resource " ... " does not exist." and the single variable part is the ResourceARN taken verbatim from the request (in the recording that value was arn:aws:observabilityadmin:us-west-2:000000000000:telemetry-rule/sim2real-probe-observabilityadmin-dup-rule-d0aaee4d-notfound — an environment-specific value that fills the template, not part of it).
Emulator: status 404 is correct, but $.Message is the literal "Rule not found." — neither the fixed text nor the ARN echo.
Why: the status matches, so clients branch correctly, but any client, log pipeline or test that surfaces or matches on the message gets text AWS never emits and loses the ARN that identifies WHICH resource was missing — the only part of the error that says what to fix.
Fix: belongs in the TagResource handler's not-found error construction (the error serializer/message template for ResourceNotFoundException), which must render "Resource {ResourceARN} does not exist." from the request's ResourceARN.
Traces: observabilityadmin-telemetry-rule-error-paths#task#6.

Cause 3 of 3: UntagResource on a non-existent telemetry rule returns the same wrong ResourceNotFoundException message (fixture observabilityadmin-telemetry-rule-error-paths, step task#7).
AWS: Smithy: UntagResource models ResourceNotFoundException (client, httpError 404) with member `Message`. Recorded behavior: HTTP 404 with $.Message = "Resource <resource-arn> does not exist." — same template as Cause 2: fixed text "Resource " / " does not exist.", variable part the request's ResourceARN.
Emulator: 404 with $.Message = "Rule not found.".
Why: same as Cause 2 — the message a client logs or asserts on is not AWS's, and it omits the ARN of the resource that was not found.
Fix: belongs in the UntagResource handler's not-found error construction; both tag-mutation handlers should share one ResourceNotFoundException message template.
Traces: observabilityadmin-telemetry-rule-error-paths#task#7.

Note: the open issues 20261105T122721Z-observabilityadmin-telemetry-pipeline-writes-admit-unauthorized-requests-instead-of.md and 20261217T091144Z-observabilityadmin-starttelemetrypipelinerefresh-admits-an-unauthorized-request-and-answers-404.md cover the unauthorized-request divergences on this service and do NOT cover any of the three causes above.

## Resolution

Causes 2 and 3 are FIXED. A tagging write mutates the resource its `ResourceARN` addresses, so
`TagResource` and `UntagResource` now refuse an ARN no record answers by naming the resource they
would have changed — "Resource {ResourceARN} does not exist.", the sentence a telemetry rule's own
update and delete already report — in one wording for every resource kind an ARN can address, since
the write takes a `ResourceARN` and no per-kind identifier. `ListTagsForResource`, the reporting
half, keeps the addressed kind's own read sentence. The change is in
`services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/state/tagging.rs`
(`tagged_resource_write_not_found`), with a state unit test over every tagged kind and both writes
and an end-to-end suite row per kind. Both replay keys report `fixed` and the whole
`observabilityadmin-telemetry-rule-error-paths` unit passes.

Cause 1 is DECLINED: it is a value of the recording's environment, not of any replayed request. The
behaviour it alleges — the tagging surface filtering a key by its `aws:` prefix — does not exist and
is now pinned against: a create carrying an `aws:tag:<name>` key, a `TagResource` adding a second one,
read back through `ListTagsForResource` and through `GetTelemetryPipeline`'s `Pipeline$Tags`, and an
`UntagResource` that takes only the key it names, on BOTH kinds the tagging operations document by
name (`tests/all/success_response_projection.rs`). Inserting that one key into the read temporarily
made steps task#7 and task#10 pass at once, so the comparator reads the emulator's map correctly and
the key is simply absent from the store; the write path stores every submitted entry verbatim and the
step that writes that pipeline's tags replays as passing, so no replayed request carries the key —
the recorded resource carried it from the recording ACCOUNT. The identical pair
`aws:tag:domain` -> `prod` appears on unrelated resources of an unrelated service in the same corpus,
which is the fingerprint of the recording environment. Serving it would mean writing the recorded
instance's own tag into a response. That replay key therefore stays open and is expected to stay
open; it is not a defect of this emulator.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 83 steps, 76 passed, 7 mismatched, score 91.6%, emulator_up=true).

Cause 1 — ListTagsForResource, fixture observabilityadmin-telemetry-pipeline-workflow step task#7 (cluster also affects task#10):
  expected status 200, actual 200
  detail: $.Tags.aws:tag:domain: missing (expected 'prod', got None)
  Expected: Tags map contains the key written by the preceding tagging step; Actual: that key is absent while sibling keys are returned.

Cause 2 — TagResource, fixture observabilityadmin-telemetry-rule-error-paths step task#6:
  expected status 404, actual 404
  detail: $.Message: value_mismatch
  Expected: "Resource arn:aws:observabilityadmin:us-west-2:000000000000:telemetry-rule/sim2real-probe-observabilityadmin-dup-rule-d0aaee4d-notfound does not exist." (fixed text "Resource " + request ResourceARN + " does not exist.")
  Actual:   "Rule not found."

Cause 3 — UntagResource, fixture observabilityadmin-telemetry-rule-error-paths step task#7:
  expected status 404, actual 404
  detail: $.Message: value_mismatch
  Expected: "Resource <request ResourceARN> does not exist."
  Actual:   "Rule not found."

Model references: Smithy ListTagsForResource output Tags @required -> TagMapOutput map<String,String>; TagResource/UntagResource errors include ResourceNotFoundException (client, httpError 404) with member Message; TagKey @length 1..128 @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ (colons permitted).

## Steps to Reproduce
1. git clone the repo and boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture observabilityadmin-telemetry-pipeline-workflow and stop at step task#7 — after the workflow tags the telemetry pipeline (including a key of the form aws:tag:<name>), POST /ListTagsForResource with that resource's ResourceARN. Observe 200 with the aws:-prefixed key missing from Tags; AWS returns it with the value that was set. Step task#10 shows the same cluster.
4. Cause 2: replay fixture observabilityadmin-telemetry-rule-error-paths to step task#6 — POST /TagResource with a ResourceARN for a telemetry rule that does not exist. Observe 404 with $.Message = "Rule not found." instead of "Resource <that ResourceARN> does not exist.".
5. Cause 3: same fixture, step task#7 — POST /UntagResource with the same non-existent telemetry-rule ARN and a TagKeys list. Observe 404 with $.Message = "Rule not found." instead of "Resource <that ResourceARN> does not exist.".
