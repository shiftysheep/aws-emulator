Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__stepfunctions.sdk-put-log-events-task-to-a-missing-stream-rejected-while-the-existing-stream-receives
Issue-Key: logs__stepfunctions.sdk-put-log-events-task-to-a-missing-stream-rejected-while-the-existing-stream-receives|_emit#20|AssertionError|assert res["status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs__stepfunctions: a Task state with an aws-sdk:cloudwatchlogs integration is not executed — the execution fails States.Runtime instead of calling PutLogEvents

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution (Task state arn:aws:states:::aws-sdk:cloudwatchlogs:putLogEvents)

## Description
Cause 1 of 1: Step Functions' AWS SDK service integration does not cover cloudwatchlogs, so a Task state naming it is never run.
AWS: recorded behavior only — a Task state whose Resource is `arn:aws:states:::aws-sdk:cloudwatchlogs:putLogEvents` performs the CloudWatch Logs call: a put to an existing stream succeeds and the events appear, while a put to a missing stream fails the task with the service's own ResourceNotFoundException, which the state machine's Catch/Pass branches then handle — so the execution ends SUCCEEDED with every branch reaching a Pass state.
Emulator: the execution ends `FAILED` with error `States.Runtime` and the cause `state 'Emit': 'arn:aws:states:::aws-sdk:cloudwatchlogs:putLogEvents' names an integration with 'cloudwatchlogs', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it`. Neither the success path nor the service-error path exists.
Why: a client whose state machine writes to CloudWatch Logs through the SDK integration gets a hard States.Runtime failure rather than the call's own result or error, so its Catch/Retry handling never runs and nothing is written; the failure also masks the modelled error the workflow was written to handle.
Fix: the Step Functions Task-state AWS SDK integration dispatcher — route `aws-sdk:cloudwatchlogs:*` to the CloudWatch Logs handler and surface that call's result/error to the state machine.
Traces: logs__stepfunctions.sdk-put-log-events-task-to-a-missing-stream-rejected-while-the-existing-stream-receives

## Evidence
logs__stepfunctions.sdk-put-log-events-task-to-a-missing-stream-rejected-while-the-existing-stream-receives:
  AssertionError: every outcome ends in a Pass state, yet the execution ended 'FAILED': 'States.Runtime' "state 'Emit': 'arn:aws:states:::aws-sdk:cloudwatchlogs:putLogEvents' names an integration with 'cloudwatchlogs', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it"
  Expected: the Task performs PutLogEvents — succeeding for the existing stream, failing with ResourceNotFoundException for the missing one — and the execution ends SUCCEEDED through its Pass branches.
  Actual: the execution fails States.Runtime; no CloudWatch Logs call is made.

## Steps to Reproduce
1. Create a log group with one existing stream, and a state machine with a Task state Resource='arn:aws:states:::aws-sdk:cloudwatchlogs:putLogEvents' (with a Catch to a Pass state) plus a role allowing logs:PutLogEvents.
2. StartExecution naming the existing stream, and again naming a stream that does not exist.
3. Both executions end FAILED with States.Runtime and the 'not one of the services this emulator makes a Task state's integration call to' cause; no events are written.
