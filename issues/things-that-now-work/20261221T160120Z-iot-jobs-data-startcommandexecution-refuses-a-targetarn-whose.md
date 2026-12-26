Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-jobs-data.start-command-execution-client-token-idempotent-and-absent-target-over-permissive
Issue-Shape-Id: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Key: iot-jobs-data-plane|StartCommandExecution|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 59a114c767d0079d9a703d7cfc457ccf9959bb16

# iot-jobs-data: StartCommandExecution refuses a targetArn whose thing is not in the registry with ResourceNotFoundException, where AWS accepts it and the execution ends TIMED_OUT

> _Note: this issue was identified against the code base at commit `59a114c767d0079d9a703d7cfc457ccf9959bb16`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCommandExecution

## Description
REOPENS 20261215T101453Z-iot-jobs-data-plane-startcommandexecution-validation--r2.md: its fix left the call refused.

Cause 1 of 1: StartCommandExecution rejects an absent target thing instead of accepting the start (failing check: iot-jobs-data.start-command-execution-client-token-idempotent-and-absent-target-over-permissive).

AWS: Smithy `StartCommandExecution` (POST /command-executions, success code 200) takes `targetArn` (@required, TargetArn, length 0-2048), documented only as "The Amazon Resource Number (ARN) of the device where the command execution is occurring" — the model states no registry-membership precondition on it, and the only resource the operation resolves is the command. Its modeled errors are ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400); AWS returns none of them for a well-formed thing ARN naming a thing that does not exist. Recorded behavior: the data plane is over-permissive about its target — a start whose `targetArn` names a thing absent from the registry is ACCEPTED with HTTP 200 and a fresh `executionId` distinct from every other execution of that command; because no device can subscribe to that phantom thing's reserved topic, the execution rests in the terminal `TIMED_OUT` state, `GetCommandExecution(executionId, targetArn)` reads it back with the absent `targetArn` recorded verbatim, and accepting the start does NOT create the thing (ListThings still does not return it). This matches the service's own treatment of such records elsewhere, already accepted in this emulator by the fixed issue 20261119T121515Z-iot-jobs-data-getcommandexecution-refuses-403-accessdeniedexception-for-a-command-execution.md, which exists only because an absent-target execution is a readable record.

Emulator: the same request is refused with HTTP 404 `ResourceNotFoundException` and the message `Thing <thingName> cannot be found.` (fixed text `Thing ` and ` cannot be found.`, with the thing name taken from the request's `targetArn` resource segment). No execution is minted, so nothing downstream of the start is reachable. This refusal was introduced by the fix for the static finding 20261215T101453Z-iot-jobs-data-plane-startcommandexecution-validation--r2.md, which read the acceptance as a validation gap; the behavioral recording shows the acceptance is the service's actual contract, so the gate added there is itself the divergence. The earlier legs of the same check pass: a repeated `clientToken` returns the same `executionId` and creates exactly one execution, and a request with no `clientToken` mints a second one — only the absent-target leg is refused.

Why: a client that starts a command against a device ARN it holds (a device decommissioned, not yet registered, or registered in another account/region view) gets a 404 where AWS gives it an execution id it can poll. The whole absent-target contract is unobservable: no execution record, no `TIMED_OUT` settlement, no `GetCommandExecution` read-back of the verbatim target, and fleet tooling that treats 404 as "retry with a different target" diverges permanently. It also makes the operation inconsistent with the control plane, which already resolves command-execution records addressed by a targetArn the registry does not hold.

Fix: remove the registry-membership precondition from StartCommandExecution's target handling in the operation's validation path — keep the FORM test on `targetArn` (an `iot` `thing/` ARN whose resource segment satisfies ThingName, refused as today) and drop the lookup against the IoT thing registry, so the handler persists the execution, publishes the request on the reserved topic, and lets the command-execution timeout sweep settle it to `TIMED_OUT` with `$NO_RESPONSE_FROM_DEVICE`; `GetCommandExecution` must keep returning the recorded `targetArn` unchanged, and no thing may be created as a side effect. Note this cause is independent of the open issue 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md (its causes 3/4 concern valueConditions and the pending-deletion wording on the same operation, and its cause 6 the timeout sweep) — none of those names the absent-target precondition, so neither covers this.

Traces: iot-jobs-data.start-command-execution-client-token-idempotent-and-absent-target-over-permissive.

## Evidence
Suite: 48/56 passed; iot-jobs-data 16/17 (94%), 1 failed. The failing check was not marked ALREADY FILED and is not OWNED by any open issue.

iot-jobs-data.start-command-execution-client-token-idempotent-and-absent-target-over-permissive:
  expected: start_command_execution(targetArn=<arn:aws:iot:<region>:<account>:thing/<name never created>>, commandArn=<existing command>, executionTimeoutSeconds=10) -> HTTP 200 {'executionId': '<new id>'}, distinct from the executions started against the registered thing; then GetCommandExecution(executionId, targetArn) reaches status 'TIMED_OUT' with targetArn echoed verbatim, and ListThings still does not return <name>.
  actual:   botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the StartCommandExecution operation: Thing <thingName> cannot be found.  (HTTP 404; the check dies on this call, so the TIMED_OUT settlement, the verbatim-target read-back and the "no thing was created" assertion are all unexercised.)

Passing legs of the same check, for scope: the repeated-clientToken start returned the same executionId and ListCommandExecutions showed exactly one execution; the no-clientToken start minted a second, distinct execution.

Model citations: StartCommandExecution input {targetArn @required TargetArn @length(0,2048), commandArn @required, parameters, executionTimeoutSeconds @range(min 1), clientToken @idempotencyToken @length(1,64) @pattern ^[\x21-\x7E]+$}; output {executionId}; errors ConflictException/InternalServerException/ResourceNotFoundException/ServiceQuotaExceededException/ThrottlingException/ValidationException; http POST /command-executions code 200. targetArn doc: "The Amazon Resource Number (ARN) of the device where the command execution is occurring." ResourceNotFoundException doc: "The specified resource does not exist."

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite); the single failure is under the `### iot-jobs-data` heading.
2. iot:CreateThing a thing, iot:CreateCommand a command in namespace AWS-IoT with a static payload, and resolve the ATS data host with iot:DescribeEndpoint(endpointType='iot:Data-ATS'); point an iot-jobs-data client at it.
3. StartCommandExecution(targetArn=<that thing's ARN>, commandArn=<the command>, clientToken=<token>) twice and once more with no clientToken — all succeed (idempotent id, then a second id).
4. Take the same thing ARN and substitute a thing name that ListThings does not return, then StartCommandExecution(targetArn=<that ghost ARN>, commandArn=<the command>, executionTimeoutSeconds=10) -> observe HTTP 404 ResourceNotFoundException 'Thing <name> cannot be found.' instead of HTTP 200 with a new executionId.
5. On AWS the accepted execution then settles: poll GetCommandExecution(executionId, targetArn=<ghost ARN>) until a terminal status -> TIMED_OUT, with targetArn echoed verbatim, and ListThings still not returning <name>. None of this is reachable against the emulator.
6. Replay iot-jobs-data.start-command-execution-client-token-idempotent-and-absent-target-over-permissive to confirm the fix.
