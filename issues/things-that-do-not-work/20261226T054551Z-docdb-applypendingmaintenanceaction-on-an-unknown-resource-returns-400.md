Issue-Source: trace-sweep-divergence
Issue-Trace: docdb-instance-not-found-envelope-variants
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: docdb-instance-not-found-envelope-variants
Issue-Shape-Id: com.amazonaws.docdb#AmazonRDSv19
Issue-Key: docdb|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: docdb|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: docdb|ApplyPendingMaintenanceAction|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19
Issue-Commit: 85b0b7dfcfc8045aa89f5f5ce7fa92a0e3d0c6e9

# DocDB ApplyPendingMaintenanceAction on an unknown resource returns 400 InvalidParameterValue instead of 404 ResourceNotFoundFault

> _Note: this issue was identified against the code base at commit `85b0b7dfcfc8045aa89f5f5ce7fa92a0e3d0c6e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ApplyPendingMaintenanceAction

## Description
Cause 1 of 1: ApplyPendingMaintenanceAction mis-classifies an unresolvable ResourceIdentifier as a parameter-validation failure instead of a not-found fault, so the HTTP status, the error code and the error message are all wrong (fixture docdb-instance-not-found-envelope-variants, step task#5).

AWS: ApplyPendingMaintenanceAction models ResourceNotFoundFault for a ResourceIdentifier that names no existing DocDB resource. Smithy: ApplyPendingMaintenanceAction errors = {InvalidDBClusterStateFault (400), InvalidDBInstanceStateFault (400), ResourceNotFoundFault}; ResourceNotFoundFault is com.amazonaws.docdb#ResourceNotFoundFault, errorKind=client, httpError=404, awsQueryError{code="ResourceNotFoundFault", httpResponseCode=404}, doc "The specified resource ID was not found." The recorded response is HTTP 404 with an awsQuery ErrorResponse whose $.ErrorResponse.Error.Code is 'ResourceNotFoundFault' and whose $.ErrorResponse.Error.Message is the fixed text 'Resource not found: ' followed by one variable part — the resource identifier exactly as the request supplied it (in the recording, the bare cluster identifier, NOT an ARN the emulator synthesised from it). InvalidParameterValue is not even a modeled error of this operation.

Emulator: answers HTTP 400 with Error.Code 'InvalidParameterValue' and Error.Message 'Unknown resource: <arn>' — i.e. the fixed text is 'Unknown resource: ' rather than 'Resource not found: ', and the variable part is a fully-qualified ARN the emulator built around the supplied identifier (recorded as arn:aws:rds:us-west-2:000000000000:cluster:sim2real-probe-docdb-nocluster-1b7fe834) rather than the identifier the request carried. The account id, region and name in that recorded ARN are per-run values, not part of the requirement; the requirement is that the message echoes the request's ResourceIdentifier verbatim after the fixed prefix 'Resource not found: '.

Why: a client cannot tell 'this resource does not exist' from 'you sent a bad parameter'. SDK error-shape matching keys off the awsQuery Error.Code, so ResourceNotFoundFault / DocDB::ResourceNotFoundFaultException is never raised and an application's not-found branch (create-if-absent, idempotent teardown, polling until a maintenance action appears) never runs; instead it sees a non-retryable validation error. Code that tests for HTTP 404 — waiters, resource-existence probes, CloudFormation-style handlers — also takes the wrong path on a 400, and any message parsing against AWS's 'Resource not found: <id>' text fails while also leaking a synthesised ARN the caller never sent.

Fix: the ApplyPendingMaintenanceAction handler's resource-resolution path in the docdb service crate: when ResourceIdentifier resolves to no cluster or instance it must raise the modeled ResourceNotFoundFault (404, awsQuery code ResourceNotFoundFault) with message 'Resource not found: ' + the request's ResourceIdentifier, instead of falling through to the generic InvalidParameterValue 'Unknown resource: <arn>' error it emits today. The error-to-status/code mapping for this operation must include ResourceNotFoundFault -> 404.

Traces: docdb-instance-not-found-envelope-variants#task#5 (expected status 404 / ResourceNotFoundFault, got 400 / InvalidParameterValue).

No open issue covers this: the other docdb replay failures in this sweep are owned by 20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md, 20261225T130125Z-docdb-deletedbcluster-publishes-a-malformed-endpoint-pair-for.md and 20261225T130125Z-docdb-published-reference-catalogs-disagree-with-the-catalogs.md, all of which are about published endpoint addresses or reference catalog contents, not about not-found error classification.

## Evidence
Fixture docdb-instance-not-found-envelope-variants, step task#5, operation ApplyPendingMaintenanceAction.

Expected (recorded AWS response):
  status: 404
  $.ErrorResponse.Error.Code: ResourceNotFoundFault
  $.ErrorResponse.Error.Message: 'Resource not found: sim2real-probe-docdb-nocluster-1b7fe834'

Actual (emulator):
  status: 400
  $.ErrorResponse.Error.Code: InvalidParameterValue
  $.ErrorResponse.Error.Message: 'Unknown resource: arn:aws:rds:us-west-2:000000000000:cluster:sim2real-probe-docdb-nocluster-1b7fe834'

Message anatomy — fixed text: 'Resource not found: '. Variable part: the ResourceIdentifier taken from the request (the probe cluster identifier above is one run's value, not a requirement). The emulator both replaces the fixed text ('Unknown resource: ') and substitutes a state-derived ARN for the request's identifier.

Model evidence (smithy_query, services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json): ApplyPendingMaintenanceAction declares ResourceNotFoundFault with httpError 404 and awsQueryError code ResourceNotFoundFault; InvalidParameterValue is not a modeled error for this operation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture docdb-instance-not-found-envelope-variants, step task#5: issue an awsQuery POST to the docdb endpoint with Action=ApplyPendingMaintenanceAction, Version=2014-10-31, a ResourceIdentifier naming a DocDB cluster that does not exist in the emulator's state, plus ApplyAction=system-update and OptInType=immediate.
3. Observe the response is HTTP 400 with ErrorResponse/Error/Code = InvalidParameterValue and Message 'Unknown resource: <synthesised ARN>'.
4. AWS answers HTTP 404 with ErrorResponse/Error/Code = ResourceNotFoundFault and Message 'Resource not found: <the ResourceIdentifier as sent>'.
