Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-role-arn-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-role-arn-length-bounds update-resource-patch-ops-on-absent-paths
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|CreateResource|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|UpdateResource|4xx->4xx|$.message
Issue-Related: 20261222T115241Z-cloudcontrolapi-updateresource-answers-409-concurrentoperationexception-instead-of-400.md
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 87562ffd82b340ceeeeeba9fd3756fdf4d6aa63f

# cloudcontrolapi: 2 net-new causes — CreateResource and UpdateResource refusals carry the wrong error class and message

> _Note: this issue was identified against the code base at commit `87562ffd82b340ceeeeeba9fd3756fdf4d6aa63f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
TWO net-new root causes on the Cloud Control API (cloudcontrolapi) refusal paths. In both the emulator refuses or parks a request with a different error class and/or a different message body from the one AWS produces for the same request, so a client that reads the error code or the message is told the wrong thing. A fixer must close BOTH causes. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 2: CreateResource enforces RoleArn's modelled @pattern/@length as a Smithy constraint refusal, where AWS instead reports the role authorization failure.
  AWS: Smithy CreateResourceInput.RoleArn targets RoleArn with @length(min:20,max:2048) and @pattern(^arn:.+:iam::[0-9]{12}:role/.+$); CreateResource's modelled client errors include InvalidRequestException (httpError 400) and GeneralServiceException (httpError 400). Recorded behavior shows the service does NOT answer a malformed/short roleArn with the generic constraint report: it takes the value through to the role-authorization step and refuses the request there with HTTP 400 and the message "Failed to perform authorization on role [<roleArn>]" — the fixed text is "Failed to perform authorization on role [" ... "]" and the only variable part is the roleArn echoed verbatim from the request (the recorded run fills it with 'arn:aws:iam::role/x', which is a per-request value and not part of the template). The response's error type is the one the emulator already returns, so the error code itself does not diverge here; only the message does.
  Emulator: the same request is answered HTTP 400 with the framework's aggregate constraint report, "2 validation errors detected: Value '<roleArn>' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+:iam::[0-9]{12}:role/.+; Value '<roleArn>' at 'roleArn' failed to satisfy constraint: Member must have length greater than or equal to 20". The refusal is made in the input-validation layer and the role is never resolved, so AWS's authorization wording never appears.
  Why: a caller that passes an unusable role ARN is told its input violated a regex/length bound rather than that the service could not assume the role, which points it at the wrong remediation (reformat the ARN vs. fix the trust policy/role). Code or test suites matching Cloud Control's documented 'Failed to perform authorization on role [...]' text never match, and the roleArn validation layer also masks every genuine authorization failure behind a constraint message.
  Fix: CreateResource's input validation / handler — RoleArn must not be rejected by the generic modelled-constraint collector on this path; the value must reach the role-authorization step, which emits the 400 'Failed to perform authorization on role [<roleArn>]' message with the submitted ARN interpolated.
  Traces: cloudcontrol-create-role-arn-length-bounds#task#1.

Cause 2 of 2: UpdateResource answers 409 ConcurrentOperationException instead of 400 ValidationException when the patched resource model fails the resource type's schema.
  AWS: Smithy UpdateResourceInput takes a @required PatchDocument (@length 1..262144, @sensitive) and a @required Identifier (@length 1..1024); its modelled 409 errors (ConcurrentOperationException, ResourceConflictException) are reserved for an identifier that genuinely has another operation in flight. Recorded behavior only for the model-validation path (the resource type's JSON schema is not part of the Smithy model): when the JSON-Patch document is applied and the resulting resource model violates that schema — here patch operations against absent paths that leave AWS::Logs::LogGroup's RetentionInDays Null, where the schema types it Integer with an enum of allowed values — the request is refused BEFORE anything is parked, with HTTP 400 and __type 'com.amazon.coral.validate#ValidationException'. The message's fixed text is "Model validation failed (" ... ")" wrapping one line per schema violation of the form "#/<propertyPath>: <schema complaint>"; the property path comes from the request's patch document and the complaints from the resource type's schema. The recorded run renders that as "Model validation failed (#/RetentionInDays: #: only 0 subschema matches out of 2\n#/RetentionInDays: expected type: Integer, found: Null\n#/RetentionInDays: failed validation constraint for keyword [enum])" — 'RetentionInDays' is the patched property named by the request, the subschema/keyword wording is this error class's fixed text.
  Emulator: the same request is answered HTTP 409 with __type 'ConcurrentOperationException' and message "Concurrent operation found for resource <identifier> with RequestToken <token>" (identifier from the request, token a generated per-run value — neither value is the finding). No model validation is performed: nothing in the response names the offending property, and the status class is conflict rather than validation.
  Why: the client gets the wrong error class for a permanently malformed patch. Retry logic reads ConcurrentOperationException as 'another operation is in flight, try again later' and retries forever, where AWS is saying 'this patch can never be applied'. The caller also never learns WHICH property its patch broke, so it cannot correct the patch document.
  Fix: UpdateResource's handler — apply the patch document to the current resource model and validate the result against the resource type's schema, emitting the ValidationException before the per-identifier in-flight/conflict bookkeeping is consulted; the conflict check must fire only for an operation actually in progress.
  Traces: update-resource-patch-ops-on-absent-paths#task#3.

Related open issues that do NOT cover these causes (the replay reports both clusters as owned by no issue, owned_by empty):
  - 20261216T194152Z-cloudcontrolapi-smithy-constraint-violation-messages-are-rendered-in.md owns the ORDER of constraint clauses and the elision of long echoed values; on the roleArn fixture that ordering now matches, and Cause 1 here is the distinct defect that AWS emits no constraint report for roleArn at all.
  - 20261222T115241Z-cloudcontrolapi-updateresource-answers-409-concurrentoperationexception-instead-of-400.md describes the same 400->409 UpdateResource step; the replay still reports this cluster as unowned (its recorded replay key is keyed differently), so it is re-filed here with the verbatim fixture/step binding. A fixer closing one should close both.
  - 20261219T092614Z-cloudcontrolapi-3-net-new-causes-updateresource-ignores-the.md owns the PatchDocument @length gap and the 200->409 refusal of a well-formed update in the same fixture (replay keys 4xx->2xx and 2xx->4xx), not this 400->409 case.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 53 fixtures, 261 steps, 246 passed, 13 mismatched, 2 blocked, score 94.3%, emulator_up true, bootstrap_signal false. Of 11 divergence clusters, 9 carry owned_by; the two below carry owned_by empty and stub_path empty.

Cause 1 — fixture cloudcontrol-create-role-arn-length-bounds, step task#1, operation CreateResource (divergence key service=cloudcontrolapi|CreateResource|status=400->400|keys=$.message), expected status 400, actual 400:
  $.message expected: 'Failed to perform authorization on role [arn:aws:iam::role/x]'
  $.message actual:   "2 validation errors detected: Value 'arn:aws:iam::role/x' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+:iam::[0-9]{12}:role/.+; Value 'arn:aws:iam::role/x' at 'roleArn' failed to satisfy constraint: Member must have length greater than or equal to 20"
  In the expected message the fixed text is 'Failed to perform authorization on role [' ... ']' and the bracketed ARN is the request's roleArn; 'arn:aws:iam::role/x' is that one request's value, not a requirement.

Cause 2 — fixture update-resource-patch-ops-on-absent-paths, step task#3, operation UpdateResource (divergence key service=cloudcontrolapi|UpdateResource|status=400->409|keys=$.__type,$.message,status), expected status 400, actual 409:
  $.__type expected 'com.amazon.coral.validate#ValidationException', got 'ConcurrentOperationException'
  $.message expected 'Model validation failed (#/RetentionInDays: #: only 0 subschema matches out of 2\n#/RetentionInDays: expected type: Integer, found: Null\n#/RetentionInDays: failed validation constraint for keyword [enum])'
  $.message actual   'Concurrent operation found for resource sim2real-probe-ccabs-4b24a802 with RequestToken a13cceda-bf70-4856-bef1-f43574e17457'
  The identifier and RequestToken in the actual message are per-run values and are not themselves the finding; the diverging status (409 vs 400), error code (ConcurrentOperationException vs ValidationException) and message template are.

Smithy (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): CreateResourceInput.RoleArn @length(20,2048) @pattern(^arn:.+:iam::[0-9]{12}:role/.+$); UpdateResourceInput.PatchDocument @required @length(1,262144) @sensitive, Identifier @required @length(1,1024); both operations model ConcurrentOperationException/ResourceConflictException at httpError 409 and InvalidRequestException/GeneralServiceException at httpError 400.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).

Cause 1 — fixture cloudcontrol-create-role-arn-length-bounds, step task#1:
3. Call CreateResource with TypeName 'AWS::Logs::LogGroup', a valid DesiredState, and a RoleArn that is both shorter than 20 characters and outside the modelled pattern (the recording uses 'arn:aws:iam::role/x').
4. Expect HTTP 400 whose message is 'Failed to perform authorization on role [<the submitted roleArn>]'.
5. Observe HTTP 400 with the generic "2 validation errors detected: Value '<roleArn>' at 'roleArn' failed to satisfy constraint: ..." report instead; the role is never resolved.

Cause 2 — fixture update-resource-patch-ops-on-absent-paths, step task#3:
6. Create an AWS::Logs::LogGroup via CreateResource, then call UpdateResource on that identifier with a PatchDocument whose operations target absent paths and leave RetentionInDays Null.
7. Expect HTTP 400 with __type 'com.amazon.coral.validate#ValidationException' and a message of the form 'Model validation failed (#/RetentionInDays: ...)' naming the offending property.
8. Observe HTTP 409 with __type 'ConcurrentOperationException' and a 'Concurrent operation found for resource <identifier> with RequestToken <token>' message, with no model-validation detail anywhere in the response.
