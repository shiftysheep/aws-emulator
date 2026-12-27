Issue-Source: trace-sweep-divergence
Issue-Trace: update-resource-patch-ops-on-absent-paths
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: update-resource-patch-ops-on-absent-paths
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|UpdateResource|4xx->4xx|$.__type
Issue-Key: cloudcontrolapi|UpdateResource|4xx->4xx|status
Issue-Related: 20261216T194152Z-cloudcontrolapi-smithy-constraint-violation-messages-are-rendered-in.md
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 8a1c15c9cde1784b7aaf966db361296546f33855

# cloudcontrolapi: UpdateResource answers 409 ConcurrentOperationException instead of 400 ValidationException when a patch removes a typed resource property

> _Note: this issue was identified against the code base at commit `8a1c15c9cde1784b7aaf966db361296546f33855`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
One net-new cause on the Cloud Control UpdateResource patch path: a PatchDocument whose operations leave a typed resource-model property Null must be refused by resource-model validation with a 400 ValidationException, but the emulator instead reports a 409 operation conflict on the identifier.

Cause 1 of 1: UpdateResource does not run the resource type's model validation over the patched model, and answers a conflict error instead.
  AWS: Smithy: UpdateResource takes a @required PatchDocument (@length 1..262144, @sensitive) and an @required Identifier, and returns ProgressEvent on success; its modelled client errors include ConcurrentOperationException (HTTP 409) and ResourceConflictException (HTTP 409), which are reserved for an identifier that genuinely has another operation in flight. Recorded behavior only for the model-validation path (the resource-type JSON schema is not part of the Smithy model): when the JSON-Patch document is applied and the resulting resource model violates the resource type's schema - here a patch operation targeting an absent path that drives AWS::Logs::LogGroup's RetentionInDays to Null, which the schema types as Integer with an enum of allowed values - the request is refused BEFORE any operation is parked, with HTTP 400 and __type 'com.amazon.coral.validate#ValidationException'. The message's fixed text is "Model validation failed (" ... ")" wrapping one line per schema violation, each of the form "#/<propertyPath>: <schema complaint>"; the property path and the complaints are derived from the request's patch document and the resource type's schema, not from any one run. For the recorded case that renders as "Model validation failed (#/RetentionInDays: #: only 0 subschema matches out of 2\n#/RetentionInDays: expected type: Integer, found: Null\n#/RetentionInDays: failed validation constraint for keyword [enum])" - 'RetentionInDays' is the patched property name taken from the request, the subschema/keyword wording is fixed text of this error class.
  Emulator: the same request is answered HTTP 409 with __type 'ConcurrentOperationException' and message "Concurrent operation found for resource <identifier> with RequestToken <uuid>" (the identifier comes from the request and the token is a generated per-run value). No model validation is performed at all: nothing in the response mentions the offending property, and the status class is 4xx-conflict rather than 4xx-validation.
  Why: a client gets the wrong error class for a malformed patch. Code that distinguishes a retryable conflict from a permanent client error will retry forever - ConcurrentOperationException reads as 'another operation is in flight, try later', while AWS is saying 'this patch can never be applied'. The client also never learns WHICH property its patch broke, because the ValidationException's per-property complaint list is absent, so it cannot correct the patch document. Hypothesis: an earlier UpdateResource on the same identifier (the one reported in 20261219T092614Z-cloudcontrolapi-3-net-new-causes-updateresource-ignores-the.md, fixture step task#2 of this same fixture, where an invalid patch is wrongly accepted with HTTP 200) is parked as a never-settling in-flight operation, and the conflict check fires ahead of any validation; even so, the missing model validation and the 409 on a request AWS rejects with 400 are the defect reported here.
  Fix: UpdateResource's handler - apply the patch document to the current resource model and validate the result against the resource type's schema, emitting the ValidationException before the per-identifier in-flight/conflict bookkeeping is consulted; the conflict check must only fire for an operation actually in progress.
  Traces: update-resource-patch-ops-on-absent-paths#task#3.

Related open issue that does NOT cover this cause: 20261219T092614Z-cloudcontrolapi-3-net-new-causes-updateresource-ignores-the.md owns the PatchDocument @length gap and a 200->409 refusal of a well-formed update in a different fixture (its replay keys are UpdateResource 4xx->2xx and 2xx->4xx); this step is the distinct 400->409 case where a patch that AWS rejects with a model-validation error is answered with a conflict error instead, and the replay reports it as owned by no issue.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (53 fixtures, 261 steps, 229 passed, 30 mismatched, score 87.7%). Divergence key service=cloudcontrolapi|UpdateResource|status=400->409|keys=$.__type,$.message,status; owned_by empty, stub_path empty.

Fixture update-resource-patch-ops-on-absent-paths, step task#3, operation UpdateResource:
  expected status 400, got 409
  $.__type: expected 'com.amazon.coral.validate#ValidationException', got 'ConcurrentOperationException'
  $.message: expected 'Model validation failed (#/RetentionInDays: #: only 0 subschema matches out of 2\n#/RetentionInDays: expected type: Integer, found: Null\n#/RetentionInDays: failed validation constraint for keyword [enum])', got 'Concurrent operation found for resource sim2real-probe-ccabs-12d19562 with RequestToken 3e003b45-74ba-4c2b-a74f-854f9ae4855e'

In the recorded message, 'RetentionInDays' is the property named by the request's patch document and the rest is this error class's fixed text; in the emulator's message the identifier and RequestToken are per-run values and are not themselves the finding - the diverging status (409 vs 400), error code (ConcurrentOperationException vs ValidationException) and message template are.

Smithy (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): UpdateResource input PatchDocument @required @length(1,262144) @sensitive, Identifier @required @length(1,1024); errors include ConcurrentOperationException httpError 409 and ResourceConflictException httpError 409.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Inspect fixture update-resource-patch-ops-on-absent-paths, step task#3: after creating an AWS::Logs::LogGroup via CreateResource, call UpdateResource on that identifier with a PatchDocument whose operation targets an absent path and leaves RetentionInDays Null.
4. Expect HTTP 400 with __type 'com.amazon.coral.validate#ValidationException' and a message of the form 'Model validation failed (#/RetentionInDays: ...)' naming the offending property.
5. Observe HTTP 409 with __type 'ConcurrentOperationException' and a 'Concurrent operation found for resource <identifier> with RequestToken <token>' message, and no model-validation detail anywhere in the response.
