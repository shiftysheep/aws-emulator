Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum lambda-web-create-web-function-tag-key-length-1-to-128 lambda-web-create-web-function-tag-value-character-set lambda-web-create-web-function-tag-value-length-0-to-256 lambda-web-create-web-function-timeout-seconds-range-3-to-900 lambda-web-web-function-timestamps-are-rfc3339-strings lambda-web-create-web-function-execution-role-arn-length-bounds
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.domainName
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.stateReason
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.revision.stateReason
Issue-Key: lambda-web|CreateWebFunction|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: d985ccf60c6c916b48b9d3e4de1ad3b9228b5383

# lambda-web CreateWebFunction 202 body carries a nonconforming domainName and wrong state reasons, and orders validation errors inversely

> _Note: this issue was identified against the code base at commit `d985ccf60c6c916b48b9d3e4de1ad3b9228b5383`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Three causes in CreateWebFunction's response/error serialization. The status codes are right; the payload fields are not.

Cause 1 of 3 - the 202 body's endpoint.domainName is a host:port literal that violates the DomainName shape, and both in-progress state reasons carry the emulator's own wording.
AWS: CreateWebFunction returns HTTP 202 (Smithy: http {method PUT, uri /2025-03-07/web-functions, code 202}) whose endpoint member is a FunctionEndpointSummary. Its domainName is required and targets DomainName with @length min 4 max 256 and @pattern ^([a-z0-9-]+\.)+[a-z]+$ - a dotted DNS name, which by construction cannot contain a colon, a port or a bare IPv4 literal. endpoint.stateReason (required, String) for an endpoint that is still coming up reads "The endpoint is being activated and is not yet invokable in any region." - fixed text, no variable parts. revision.stateReason (FunctionRevisionSummary.stateReason, required, String) is likewise drawn from the service's own in-progress vocabulary; the recording asserts its shape rather than a literal (recorded behavior only - the model documents it merely as "The reason for the current state of the revision").
Emulator: endpoint.domainName is serialized as '127.0.0.1:41189' (and '127.0.0.1:33559' in the other fixture) - a host:port that matches neither the DomainName @pattern nor the recorded shape; the per-run port is incidental, the defect is that the published value is not a domain name at all. endpoint.stateReason is 'The endpoint is being created.' instead of AWS's activation wording, and revision.stateReason is 'The revision is being created.', which does not satisfy the recorded shape either.
Why: domainName is the address a client dials to invoke the function. A value that is not a DNS name fails SDK/response validation against the DomainName pattern, cannot be used to build an https:// URL with a host header, and breaks anything that stores or compares it as a domain. The state reasons are the strings clients surface and poll on, so progress reporting and any wait-for-active loop keyed on the documented wording never match. Two open behavioral issues already report the consequence of an unusable domainName from the other direction (20261229T135648Z-kms-lambda-web-a-cmk-encrypted-web-function.md and 20261229T135648Z-lambda-web-logs-web-function-console-output-and.md, both describing a '<hash>.lambda-web.<region>.localhost' name); neither owns this wire step and neither covers the state-reason wording, so this is filed net-new.
Fix: the CreateWebFunction response serializer / endpoint publisher that fills FunctionEndpointSummary.domainName (it must emit a name satisfying ^([a-z0-9-]+\.)+[a-z]+$ that the emulator actually serves, carrying any port elsewhere), and the function/revision state machine that supplies endpoint.stateReason and revision.stateReason for the creating state.
Traces: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum#task#6, plus lambda-web-create-web-function-tag-key-length-1-to-128#task#6, lambda-web-create-web-function-tag-value-character-set#task#6, lambda-web-create-web-function-tag-value-length-0-to-256#task#6 and lambda-web-create-web-function-timeout-seconds-range-3-to-900#task#6, #task#7.

Cause 2 of 3 - the same nonconforming domainName on a create whose other fields are clean.
AWS: as Cause 1 - endpoint.domainName must satisfy DomainName @length 4..256 @pattern ^([a-z0-9-]+\.)+[a-z]+$.
Emulator: '127.0.0.1:33559'. This cluster isolates the domainName defect from the state-reason defects, so it must be re-replayed on its own after a fix.
Why: same as Cause 1 - the published endpoint address is unusable as a domain name.
Fix: same component as Cause 1 (the endpoint publisher behind FunctionEndpointSummary.domainName).
Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6.

Cause 3 of 3 - a ValidationException reporting two failures on one member lists them in the wrong order.
AWS: CreateWebFunction with revisionConfig.serviceConfig.executionRoleArn too short AND not matching the role-ARN pattern (Smithy: ServiceConfig.executionRoleArn required, RoleArn @length min 20 max 2048, @pattern ^arn:(aws[a-z-]*):iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$; error ValidationException httpError 400) returns HTTP 400 with the aggregate message "N validation errors detected: " followed by the per-failure clauses joined by "; ". For a single member failing both constraints, the pattern clause precedes the length clause: "2 validation errors detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at '<member path>' failed to satisfy constraint: Member must have length greater than or equal to <min>". Fixed text is the "N validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: " and "Member must have length greater than or equal to " framing; the variable parts are the offending value, the member path (revisionConfig.serviceConfig.executionRoleArn), the pattern and the minimum, all taken from the request and the model (recorded behavior only for the clause order).
Emulator: status and framing are right (400, same count, same two clauses) but the clauses are emitted in the opposite order - the length clause first, then the pattern clause - so the message string does not match.
Why: clients and tests that match a validation message by prefix or by the first reported constraint see the wrong failure attributed to the request, and any assertion on the exact message text fails even though the request was correctly refused.
Fix: the validation-error aggregator for CreateWebFunction - emit per-member constraint clauses in AWS's order (pattern before length) when one member fails multiple constraints.
Traces: lambda-web-create-web-function-execution-role-arn-length-bounds#task#1.

## Evidence
Cause 1 (fixture lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum, step task#6, cluster of 6 steps; status 202 expected and returned):
  $.endpoint.domainName: expected a value satisfying the recorded shape (DomainName @pattern ^([a-z0-9-]+\.)+[a-z]+$, @length 4..256), got '127.0.0.1:41189'.
  $.endpoint.stateReason: expected 'The endpoint is being activated and is not yet invokable in any region.', got 'The endpoint is being created.'
  $.revision.stateReason: expected a value satisfying the recorded shape, got 'The revision is being created.'
  divergence_key: service=lambda-web|CreateWebFunction|status=202->202|keys=$.endpoint.domainName,$.endpoint.stateReason,$.revision.stateReason

Cause 2 (fixture lambda-web-web-function-timestamps-are-rfc3339-strings, step task#6; status 202 expected and returned):
  $.endpoint.domainName: expected a value satisfying the recorded shape, got '127.0.0.1:33559'.
  divergence_key: service=lambda-web|CreateWebFunction|status=202->202|keys=$.endpoint.domainName
  (The two ports differ per run; the invariant breached in both is that the value is a host:port literal rather than a dotted DNS name.)

Cause 3 (fixture lambda-web-create-web-function-execution-role-arn-length-bounds, step task#1; status 400 expected and returned):
  Expected $.message: "2 validation errors detected: Value 'arn:aws:iam::role/x' at 'revisionConfig.serviceConfig.executionRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-z-]*):iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+; Value 'arn:aws:iam::role/x' at 'revisionConfig.serviceConfig.executionRoleArn' failed to satisfy constraint: Member must have length greater than or equal to 20"
  Actual   $.message: the same two clauses with the length clause first and the pattern clause second.
  divergence_key: service=lambda-web|CreateWebFunction|status=400->400|keys=$.message

Model evidence: FunctionEndpointSummary.domainName -> DomainName, required, @length min 4 max 256, @pattern ^([a-z0-9-]+\.)+[a-z]+$; FunctionEndpointSummary.stateReason and FunctionRevisionSummary.stateReason required Strings; ServiceConfig.executionRoleArn -> RoleArn @length min 20 max 2048 @pattern ^arn:(aws[a-z-]*):iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$; CreateWebFunction http code 202, error ValidationException httpError 400.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1 - fixture lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum, step task#6: PUT /2025-03-07/web-functions (CreateWebFunction) with a valid functionName, revisionConfig and endpointConfig. Read the 202 body: endpoint.domainName is '127.0.0.1:<port>' (fails DomainName's pattern), endpoint.stateReason is 'The endpoint is being created.' instead of 'The endpoint is being activated and is not yet invokable in any region.', and revision.stateReason is 'The revision is being created.'
4. Cause 2 - fixture lambda-web-web-function-timestamps-are-rfc3339-strings, step task#6: the same create; endpoint.domainName is again a host:port literal.
5. Cause 3 - fixture lambda-web-create-web-function-execution-role-arn-length-bounds, step task#1: CreateWebFunction with revisionConfig.serviceConfig.executionRoleArn = 'arn:aws:iam::role/x' (both shorter than 20 and non-matching). The 400 ValidationException message lists the length clause before the pattern clause; AWS lists the pattern clause first.
