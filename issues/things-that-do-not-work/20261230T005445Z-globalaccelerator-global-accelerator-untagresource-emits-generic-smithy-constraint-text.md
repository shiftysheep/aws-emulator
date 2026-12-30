Issue-Source: trace-sweep-divergence
Issue-Trace: globalaccelerator-untag-resource-key-count-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: globalaccelerator-untag-resource-key-count-bounds
Issue-Shape-Id: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Key: globalaccelerator|UntagResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Trace-Services: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Commit: fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365

# Global Accelerator UntagResource emits generic Smithy constraint text instead of InvalidArgumentException "Invalid parameter."

> _Note: this issue was identified against the code base at commit `fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
One cause.

Cause 1 of 1: UntagResource rejects an over-long TagKeys list with the wrong error MESSAGE (fixture globalaccelerator-untag-resource-key-count-bounds, step task#3).

AWS: Smithy (services/service-com-amazonaws-globalaccelerator-globalaccelerator-v20180706/smithy-model/com-amazonaws-globalaccelerator-globalaccelerator-v20180706.json): UntagResource input {ResourceArn @required @length 1..1011, TagKeys @required, target com.amazonaws.globalaccelerator#TagKeys = list<TagKey> @length min 0 max 200, TagKey @length 1..128}; modeled errors AcceleratorNotFoundException (client/404), InvalidArgumentException (client/400, doc "An argument that you specified is invalid."), InternalServiceErrorException (server/500). Global Accelerator is an awsJson1_1 service that does NOT surface the AWS smithy-validation sentence for constraint violations; it answers an out-of-range TagKeys list with HTTP 400, __type InvalidArgumentException and the fixed, entirely static message text "Invalid parameter." — there are no variable parts in that message at all (no member name, no count, no limit). The recorded response for this step is status 400 with __type InvalidArgumentException and Message "Invalid parameter.".

Emulator: status 400 and __type InvalidArgumentException both match, but the message body is the generic Smithy constraint-violation sentence instead. Replay detail: "$.Message: value_mismatch (expected 'Invalid parameter.', got \"1 validation error detected: Value '201 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200\")". The emulator is rendering the @length violation through a shared constraint-reporting helper (which interpolates the member name 'tagKeys', the offending item count and the modeled bound) rather than through Global Accelerator's own error text. The '201 items' count and the 200 bound in the emulator's text are this recording's fill-in; the defect is the message TEMPLATE, which AWS has no variable parts in.

Why: an error message is part of the contract for the error class. A client (or an SDK retry/telemetry layer, a log-assertion test, or a user-facing error surface) that matches Global Accelerator's documented "Invalid parameter." text — or merely reads the message to a human — gets a sentence real Global Accelerator never emits, naming a lowercase wire member ('tagKeys') and an internal constraint phrasing. Conversely, any client that only learns of the limit from the message now sees a different limit vocabulary than production, and anything diffing emulator responses against recorded AWS responses reports a spurious difference on every over-limit UntagResource call. The same generic helper will mis-word every other @length / @range rejection in this service, so the blast radius is wider than this one operation.

Fix: the UntagResource handler's input validation (and the shared constraint-violation-to-error mapping it delegates to) in the globalaccelerator service crate — when a Global Accelerator input constraint such as TagKeys @length max 200 is violated, raise InvalidArgumentException with the service's own static message "Invalid parameter." and HTTP 400, instead of formatting the generic "N validation error(s) detected: Value ... at '<member>' failed to satisfy constraint: ..." sentence. Status (400) and __type (InvalidArgumentException) are already correct and must not change.

Note on related work: the open issue 20261228T182036Z-globalaccelerator-global-accelerator-tag-state-and-invalidargumentexception-validation-diverge.md covers other globalaccelerator InvalidArgumentException misclassifications (ListTagsForResource / CreateCrossAccountAttachment / DescribeCrossAccountAttachment) and the tag-state write loss; it does NOT carry this UntagResource step's replay key and does not cover this message-text defect, so it is filed separately here.

Traces: globalaccelerator-untag-resource-key-count-bounds#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 99 steps, 79 passed, 20 mismatched, score 79.8%) produced 5 divergence clusters, all service=globalaccelerator; four carry owned_by (the open tag-state/InvalidArgumentException issue) and are skipped. The remaining, net-new cluster:

globalaccelerator-untag-resource-key-count-bounds#task#3 — operation UntagResource, verdict=mismatch, expected_status 400, actual_status 400, stub_path empty, owned_by empty.
  divergence_key: service=globalaccelerator|UntagResource|status=400->400|keys=$.Message
  Expected: HTTP 400, __type InvalidArgumentException, Message "Invalid parameter."
  Actual:   HTTP 400, __type InvalidArgumentException, Message "1 validation error detected: Value '201 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200"
  detail: "$.Message: value_mismatch (expected 'Invalid parameter.', got \"1 validation error detected: Value '201 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200\")"

Message anatomy: AWS's "Invalid parameter." is 100% fixed text with no request- or state-derived parts. The emulator's sentence interpolates request-derived parts ('201 items', 'tagKeys') and the modeled bound (200); the '201'/'200' values are this recording's fill-in, not the requirement.

Model grounding: UntagResource.TagKeys is @required with target TagKeys = list @length min 0 max 200 (member TagKey @length 1..128); UntagResource's modeled errors are AcceleratorNotFoundException (404), InternalServiceErrorException (500) and InvalidArgumentException (client, httpError 400, Message: ErrorMessage, doc "An argument that you specified is invalid.").

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. Call replay_wire_corpus() for trace set simparity-wire-aws-v1 and inspect the globalaccelerator cluster whose divergence_key is service=globalaccelerator|UntagResource|status=400->400|keys=$.Message.
3. Reproduce directly: replay fixture globalaccelerator-untag-resource-key-count-bounds to step task#3 — create an accelerator, then call UntagResource against its ResourceArn with a TagKeys list holding more than 200 keys (the fixture sends 201).
4. Expected (AWS/recording): HTTP 400, awsJson1_1 body with __type "InvalidArgumentException" and Message exactly "Invalid parameter.".
   Observed (emulator): HTTP 400 and __type "InvalidArgumentException" are correct, but Message is the generic constraint sentence "1 validation error detected: Value '201 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200".
5. After the fix, re-replay globalaccelerator-untag-resource-key-count-bounds#task#3 and confirm the Message is the service's static "Invalid parameter." with status and __type unchanged.
