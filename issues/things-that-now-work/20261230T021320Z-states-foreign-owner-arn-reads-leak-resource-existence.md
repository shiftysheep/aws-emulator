Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns stepfunctions-state-machine-version-alias-activity-and-tag-refusals stepfunctions-test-state-validation-and-arn-refusals-across-operations
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|DescribeExecution|4xx->4xx|$.Message
Issue-Key: states|DescribeExecution|4xx->4xx|$.__type
Issue-Key: states|DescribeMapRun|4xx->4xx|$.Message
Issue-Key: states|DescribeMapRun|4xx->4xx|$.__type
Issue-Key: states|DescribeStateMachineForExecution|4xx->4xx|$.Message
Issue-Key: states|DescribeStateMachineForExecution|4xx->4xx|$.__type
Issue-Key: states|ListExecutions|4xx->4xx|$.Message
Issue-Key: states|ListExecutions|4xx->4xx|$.__type
Issue-Key: states|GetExecutionHistory|4xx->4xx|$.Message
Issue-Key: states|GetExecutionHistory|4xx->4xx|$.__type
Issue-Key: states|ListTagsForResource|4xx->2xx|$.Message
Issue-Key: states|ListTagsForResource|4xx->2xx|$.__type
Issue-Key: states|ListTagsForResource|4xx->2xx|status
Issue-Key: states|DescribeActivity|4xx->4xx|$.Message
Issue-Key: states|DescribeActivity|4xx->4xx|$.__type
Issue-Key: states|DescribeStateMachine|4xx->4xx|$.Message
Issue-Key: states|DescribeStateMachine|4xx->4xx|$.__type
Issue-Key: states|StopExecution|4xx->4xx|$.Message
Issue-Key: states|StopExecution|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states foreign-owner ARN reads leak resource existence instead of AccessDeniedException

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExecution

## Description
Nine Step Functions read operations answer a syntactically valid ARN that names a DIFFERENT AWS account with their own not-found error (or with a success body) instead of refusing the request at the authorization boundary. AWS evaluates the caller's authorization BEFORE it resolves the resource, so a cross-account ARN is refused with the framework error `com.amazon.coral.service#AccessDeniedException` and the message `User: <caller principal ARN> is not authorized to access this resource` — fixed text `User: ` ... ` is not authorized to access this resource` with the caller's own principal ARN substituted — and never with an error that reveals whether the named resource exists. The emulator instead resolves the ARN in its own store, finds nothing, and reports the per-resource not-found error, so existence in the foreign account is reported from the emulator's local store. This is ONE fault (authorization is not evaluated ahead of resource resolution) reaching nine operations, each of which is listed as its own cause below so each can be closed.

Cause 1 of 9: DescribeExecution.
AWS: recorded behavior only — the Smithy model for DescribeExecution declares only ExecutionDoesNotExist, InvalidArn and the Kms* errors, so AccessDeniedException is a service-common/framework refusal the model does not list. The recording shows HTTP 400 with `__type` `com.amazon.coral.service#AccessDeniedException` and member `Message` (capital M, the Coral envelope, not the `message` the modelled errors use) = `User: arn:aws:iam::000000000000:user/emulator is not authorized to access this resource`.
Emulator: HTTP 400 with `__type` `com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist` and `Message` = `Execution Does Not Exist: '<executionArn>'`.
Why: a client that distinguishes an authorization failure from a missing execution retries or creates where it should escalate credentials, and the emulator discloses (negatively) whether an execution exists in an account the caller cannot read.
Fix: the authorization/owner-account gate that must run ahead of resource resolution in the DescribeExecution handler.
Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#2 (and #task#3, #task#4 in the same cluster).

Cause 2 of 9: DescribeMapRun. Same AWS refusal (`com.amazon.coral.service#AccessDeniedException`, `Message` = `User: <caller principal ARN> is not authorized to access this resource`). Emulator answers `com.amazonaws.swf.service.v2.model#ResourceNotFound` with `Resource not found: '<mapRunArn>'`. Fix: DescribeMapRun handler's authorization gate. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#8 (cluster also covers #task#9, #task#10).

Cause 3 of 9: DescribeStateMachineForExecution. AWS: the same AccessDeniedException refusal. Emulator: `com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist`, `Execution Does Not Exist: '<executionArn>'`. Fix: DescribeStateMachineForExecution handler's authorization gate. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#11 (cluster also covers #task#12, #task#13).

Cause 4 of 9: ListExecutions. AWS: the same AccessDeniedException refusal. Emulator: `com.amazonaws.swf.service.v2.model#StateMachineDoesNotExist`, `State Machine Does Not Exist: '<stateMachineArn>'`. Fix: ListExecutions handler's authorization gate. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#14 (cluster also covers #task#15, #task#16).

Cause 5 of 9: GetExecutionHistory. AWS: the same AccessDeniedException refusal. Emulator: `com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist`. Fix: GetExecutionHistory handler's authorization gate. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#23 (cluster also covers #task#24, #task#25).

Cause 6 of 9: ListTagsForResource — the most severe of the set, because the emulator does not refuse at all. AWS: HTTP 400, `com.amazon.coral.service#AccessDeniedException`, `Message` = `User: <caller principal ARN> is not authorized to access this resource`. Emulator: HTTP 200 with a tag listing body and no `__type`/`Message` at all. Why: a caller is told a cross-account resource's tags were read successfully. Fix: ListTagsForResource handler's authorization gate (it currently has none). Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#26 (cluster also covers #task#27, #task#28).

Cause 7 of 9: DescribeActivity. AWS: the same AccessDeniedException refusal. Emulator: `com.amazonaws.swf.service.v2.model#ActivityDoesNotExist`, `Activity Does Not Exist: '<activityArn>'`. Fix: DescribeActivity handler's authorization gate. Traces: stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns#task#2 (cluster also covers #task#3, #task#4 and stepfunctions-state-machine-version-alias-activity-and-tag-refusals#task#13).

Cause 8 of 9: DescribeStateMachine. AWS: the same AccessDeniedException refusal. Emulator: `com.amazonaws.swf.service.v2.model#StateMachineDoesNotExist`, `State Machine Does Not Exist: '<stateMachineArn>'`. Fix: DescribeStateMachine handler's authorization gate. Traces: stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns#task#5 (cluster also covers #task#6, #task#7 and stepfunctions-state-machine-version-alias-activity-and-tag-refusals#task#20).

Cause 9 of 9: StopExecution. AWS: the same AccessDeniedException refusal — note this is a WRITE, so the gate is not read-only. Emulator: `com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist`. Fix: StopExecution handler's authorization gate. Traces: stepfunctions-test-state-validation-and-arn-refusals-across-operations#task#13.

## Evidence
Replay of trace set simparity-wire-aws-v1, 9 mismatch clusters, all service=states, all with empty stub_path and empty owned_by.

Cause 1 — DescribeExecution, fixture stepfunctions-foreign-owner-and-empty-arn-reads-across-operations step task#2 (status 400 -> 400):
  $.__type: expected 'com.amazon.coral.service#AccessDeniedException', got 'com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist'
  $.Message: expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to access this resource', got "Execution Does Not Exist: 'arn:aws:states:us-west-2:111122223333:execution:sim2real-probe-sfn-wire-sm-0a1b2c3d:sim2real-probe-sfn-wire-exec-2c3d4e5f'"
  (affected 5 steps)

Cause 2 — DescribeMapRun, same fixture task#8: expected AccessDeniedException / the same Message; got 'com.amazonaws.swf.service.v2.model#ResourceNotFound' with "Resource not found: 'arn:aws:states:us-west-2:111122223333:mapRun:...'" (affected 3 steps)

Cause 3 — DescribeStateMachineForExecution, same fixture task#11: got 'ExecutionDoesNotExist' (affected 3 steps)

Cause 4 — ListExecutions, same fixture task#14: got 'StateMachineDoesNotExist' (affected 3 steps)

Cause 5 — GetExecutionHistory, same fixture task#23: got 'ExecutionDoesNotExist' (affected 3 steps)

Cause 6 — ListTagsForResource, same fixture task#26 (status expected 400, got 200): $.__type missing (expected 'com.amazon.coral.service#AccessDeniedException', got None); $.Message missing (affected 3 steps)

Cause 7 — DescribeActivity, fixture stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns task#2: got 'ActivityDoesNotExist' (affected 4 steps)

Cause 8 — DescribeStateMachine, fixture stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns task#5: got 'StateMachineDoesNotExist' (affected 4 steps)

Cause 9 — StopExecution, fixture stepfunctions-test-state-validation-and-arn-refusals-across-operations task#13: got 'ExecutionDoesNotExist'

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): DescribeExecution errors = ExecutionDoesNotExist, InvalidArn, Kms* — AccessDeniedException is not modelled on any of these operations, so it is a service-common Coral refusal (note the capital-M `Message` member, which differs from the `message` the modelled errors serialize).

## Steps to Reproduce
1. git clone the repo and boot the emulator from it.
2. Replay the wire corpus (replay_wire_corpus).
3. Replay fixture stepfunctions-foreign-owner-and-empty-arn-reads-across-operations and inspect steps task#2, task#8, task#11, task#14, task#23, task#26; fixture stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns steps task#2 and task#5; fixture stepfunctions-test-state-validation-and-arn-refusals-across-operations step task#13.
4. Each step sends a well-formed ARN whose account id is 111122223333 (not the caller's 000000000000). Observe the emulator answers the per-resource not-found error (or HTTP 200 for ListTagsForResource) instead of 400 com.amazon.coral.service#AccessDeniedException with Message 'User: <caller principal ARN> is not authorized to access this resource'.
