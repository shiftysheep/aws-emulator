Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-create-image-code-artifact-uri-length-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-create-image-code-artifact-uri-length-edge lambdamicrovms-tag-key-pattern-grammar
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmImage|4xx->2xx|$.message
Issue-Key: lambda-microvms|CreateMicrovmImage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|CreateMicrovmImage|4xx->2xx|status
Issue-Key: lambda-microvms|TagResource|4xx->4xx|$.message
Issue-Key: lambda-microvms|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|TagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda-microvms: modeled input constraints are not enforced before the request is accepted or the resource is resolved

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
Two causes, both in the lambdamicrovms service: a modeled constraint is not checked at all on one operation, and on another it is checked only after the target resource has been resolved, so the request takes the wrong terminal verdict entirely (not merely wrong wording). This is distinct from the message-wording bundle filed alongside it.

Cause 1 of 2: CreateMicrovmImage accepts a codeArtifact.uri longer than the modelled maximum and creates the image.
AWS: Smithy com.amazonaws.lambdamicrovms#CreateMicrovmImage, POST /2025-09-09/microvm-images, success code 201, modeled error ValidationException (errorKind=client, @httpError 400). Input member codeArtifact targets the union CodeArtifact whose member uri targets NonBlankString with @length min 1 max 2048 and @pattern ^[^\s]+$. A uri whose length exceeds the maximum violates that constraint, so AWS refuses the call with 400 ValidationException and never creates the image; the body message has the service-standard shape 'N validation error(s) detected: Value '<the rejected value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>', where 'validation error detected: Value ', ' at ', ' failed to satisfy constraint: Member must have length less than or equal to ' is the fixed text and the count, the rejected value, the member path ('codeArtifact.uri') and the limit come from the request and the model. The particular over-long URI in the recording is only the per-run value filling that slot.
Emulator: returns 201 Created with a normal CreateMicrovmImage response body and no message member at all - the over-length URI is stored and an image version is created. Replay of fixture lambda-microvms-create-image-code-artifact-uri-length-edge step task#1 reports 'status: expected 400, got 201' and '$.message: missing'.
Why: a client that relies on the service to reject an out-of-range artifact URI gets a resource that AWS would never have created; subsequent reads return state that cannot exist on AWS, and client-side error handling for ValidationException is never exercised. Because the length boundary is not enforced, the emulator and AWS disagree about which images exist, not just about an error string.
Fix: CreateMicrovmImage's input validation in the lambdamicrovms service crate - apply the @length/@pattern constraints of CodeArtifact.uri (and the sibling members validated from the same model) before the handler mutates state, emitting ValidationException/400 on violation.
Traces: lambda-microvms-create-image-code-artifact-uri-length-edge#task#1.

Cause 2 of 2: TagResource resolves the target resource before validating the Tags map, so an invalid tag key is answered 404 ResourceNotFoundException instead of 400 ValidationException.
AWS: Smithy com.amazonaws.lambdamicrovms#TagResource, POST /2017-03-31/tags/{Resource}, success 204, modeled errors ValidationException (@httpError 400) and ResourceNotFoundException (@httpError 404). Input member Tags targets the map Tags whose key targets TagKey with @length min 1 max 128 and @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$. A key containing a character outside that class violates the key constraint, and AWS rejects such a request with 400 ValidationException BEFORE it looks the resource up, with message '1 validation error detected: Value '<the rendered tag map>' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]' - everything outside the quoted value is fixed text; the quoted value is the request's tag map rendered as '{key=value}' and the bracketed constraint list restates the model's key constraints.
Emulator: answers 404 with x-amzn-errortype 'ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/' and message 'MicroVMImage not found for MicroVMImageID: <image arn>', i.e. it performs the resource lookup first and never reaches tag-key validation. Replay of fixture lambdamicrovms-tag-key-pattern-grammar step task#1 reports 'status: expected 400, got 404' plus the message and error-type mismatches. (Hypothesis: the handler's lookup also fails to resolve a microvm-image ARN it should resolve; whichever way that resolves, validation must run first, so the 404 is unreachable on AWS for this input.)
Why: a client that sends a malformed tag key is told the resource does not exist. It retries or recreates the resource instead of fixing the tag, and SDK error handling keyed on ValidationException never fires; a 404 is also not retried the way a validation failure is surfaced to the caller.
Fix: TagResource's handler in the lambdamicrovms service crate - run Tags key/value constraint validation (shared with UntagResource's TagKeys validation) before resolving the {Resource} ARN against state.
Traces: lambdamicrovms-tag-key-pattern-grammar#task#1.

Related open issues, neither of which carries these replay keys: 20261227T135259Z-lambda-microvms-over-length-path-label-400-refusals.md (400 message text for over-length path labels) and 20261228T030048Z-lambda-microvms-createmicrovmimage-discards-the-request-s-baseimageversion.md (CreateMicrovmImage baseImageVersion echo).

## Evidence
Wire corpus simparity-wire-aws-v1 replay, 2 divergence clusters (verdict mismatch), both service lambda-microvms:

Cause 1 - fixture lambda-microvms-create-image-code-artifact-uri-length-edge, step task#1, CreateMicrovmImage:
  expected status 400, actual status 201
  detail: status: expected 400, got 201; $.message: missing (expected "1 validation error detected: Value 's3://<bucket>/<key longer than the 2048-char maximum>' at 'codeArtifact.uri' failed to satisfy constraint: ...")
  Expected (AWS): 400 ValidationException refusing the over-length codeArtifact.uri; no image created.
  Actual (emulator): 201 with a full CreateMicrovmImage response body; no message member.

Cause 2 - fixture lambdamicrovms-tag-key-pattern-grammar, step task#1, TagResource:
  expected status 400, actual status 404
  detail: $.message: value_mismatch (expected "1 validation error detected: Value '{team#core=v1}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]", got 'MicroVMImage not found for MicroVMImageID: <microvm-image arn>'); $headers.x-amzn-errortype: shape_mismatch (got 'ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/')
  Expected (AWS): 400 ValidationException naming the offending tag map and the key constraints.
  Actual (emulator): 404 ResourceNotFoundException from a resource lookup that ran before validation.
  (Values shown - bucket/key, tag key, ARN - are the per-run fillers of the message template, not part of the requirement.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point a lambda-microvms client at its data listener.
2. Cause 1: call CreateMicrovmImage with a valid name/baseImageArn/buildRoleArn and codeArtifact={'uri': 's3://some-bucket/' + 'k'*3000} (any uri longer than 2048 characters). Observe HTTP 201 and a created image version; AWS answers 400 ValidationException ('... at 'codeArtifact.uri' failed to satisfy constraint: Member must have length less than or equal to 2048') and creates nothing. Repeat with a 2048-char uri to confirm the boundary is simply unchecked.
3. Cause 2: call TagResource on any microvm-image ARN with Tags={'team#core': 'v1'} (a key containing '#', outside the TagKey pattern). Observe HTTP 404 ResourceNotFoundException 'MicroVMImage not found for MicroVMImageID: <arn>'; AWS answers 400 ValidationException naming 'tags' and the map-key constraints, regardless of whether the resource exists. Repeat against an ARN that does exist in emulator state to confirm validation still does not run first.
4. Or re-replay the wire corpus: fixtures lambda-microvms-create-image-code-artifact-uri-length-edge (task#1) and lambdamicrovms-tag-key-pattern-grammar (task#1).
