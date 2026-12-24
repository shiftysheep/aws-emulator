Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.start-execution-sync-report-members-and-epoch-dates stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded stepfunctions.start-execution-sync-task-non-arn-state-machine-fails-rejected stepfunctions.sync-parameters-context-path-absent-from-execution-input-fails-states-runtime
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.start-execution-sync-report-members-and-epoch-dates|run#16|AssertionError|assert d["status"] == "SUCCEEDED", f"parent ended {d['status']!r}: {d.get('error')!r} {d.get('cause')!r}"
Issue-Key: stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded|run#18|TypeError|assert _ISO_MS.match(started["StartDate"]), (
Issue-Key: stepfunctions.start-execution-sync-task-non-arn-state-machine-fails-rejected|run#20|AssertionError|assert d.get("error") == "StepFunctions.InvalidArnException", (
Issue-Key: stepfunctions.sync-parameters-context-path-absent-from-execution-input-fails-states-runtime|run#20|AssertionError|assert searched == expected_context, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# stepfunctions: 4 causes in the StartSyncExecution task — a granted role is denied states:StartSyncExecution, SDK-integration timestamps are epoch numbers instead of ISO-8601 strings, a non-ARN target raises the wrong error, and the quoted context object carries RedriveCount

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSyncExecution

## Description
Four root causes around the states:startExecution.sync / StartSyncExecution surface and the serialization of SDK-integration task results.

Cause 1 of 4: a role that is granted states:StartSyncExecution is still denied.
AWS: a Task whose role policy allows states:StartSyncExecution on the target state machine performs the synchronous start and the parent reports the child's members. recorded behavior only.
Emulator: the parent execution ends FAILED with error `StepFunctions.AWSStepFunctionsException` and a cause carrying `User: <assumed-role-arn> is not authorized to perform: states:StartSyncExecution on resource: <state-machine-arn> because no identity-based policy allows the states:StartSyncExecution action` — i.e. the authorizer does not recognise the grant for this action.
Why: the whole synchronous-child pattern is unusable even with a correct policy; a client debugging it chases a policy that is already right.
Fix: the authorizer's action matching for states:StartSyncExecution (the Task's credential/authorization path).
Traces: stepfunctions.start-execution-sync-report-members-and-epoch-dates.

Cause 2 of 4: AWS SDK-integration task results serialize timestamps as epoch numbers.
AWS: in an AWS SDK integration's result the Smithy timestamp members are rendered as ISO-8601 UTC strings with millisecond precision — `<YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>.<mmm>Z` — so `StartDate` in the result of `aws-sdk:sfn:startExecution`/`describeExecution` is a string. Smithy: StartExecutionOutput.startDate and DescribeExecutionOutput.startDate target Timestamp.
Emulator: emits a floating-point epoch value, so the member is a number and any ISO-8601 match or string operation on it fails.
Why: a state machine that passes StartDate into a Choice string comparison, a Format template or a downstream API gets a number where AWS sends a timestamp string.
Fix: the AWS SDK-integration result serializer's timestamp rendering.
Traces: stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded.

Cause 3 of 4: a non-ARN state machine in a sync start raises the wrong task error.
AWS: `states:startExecution.sync` given a StateMachineArn that is not an ARN fails the task with error `StepFunctions.InvalidArnException`. Smithy: StartSyncExecution/StartExecution model InvalidArn (client, httpError 400), which Step Functions surfaces to the task as StepFunctions.InvalidArnException.
Emulator: fails with the generic `StepFunctions.AWSStepFunctionsException`.
Why: a Retry/Catch entry that names StepFunctions.InvalidArnException never matches, so a permanent input error is retried or escapes handling.
Fix: the optimized states:startExecution integration's error mapping.
Traces: stepfunctions.start-execution-sync-task-non-arn-state-machine-fails-rejected.

Cause 4 of 4: the context object quoted in a States.Runtime cause carries RedriveCount and the wrong member order.
AWS: when a Parameters context path is absent from the execution input, the cause quotes the run's context object with Execution members in the order Id, Input, Name, RoleArn, StartTime, and WITHOUT a RedriveCount member. recorded behavior only.
Emulator: emits Id, Input, StartTime, Name, RoleArn, RedriveCount — a reordered Execution block with an extra member.
Why: anything that parses the context object out of the cause (or compares it) sees a different document than AWS's.
Fix: the context-object serializer used when building the failure cause.
Traces: stepfunctions.sync-parameters-context-path-absent-from-execution-input-fails-states-runtime.

## Evidence
Cause 1 — parent ended 'FAILED': 'StepFunctions.AWSStepFunctionsException' 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: states:StartSyncExecution on resource: arn:aws:states:<region>:<account>:stateMachine:<name> because no identity-based policy allows the states:StartSyncExecution action (Service: AWSStepFunctions; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)' — the role was granted that action.
Cause 2 — the check matched started["StartDate"] against an ISO-8601-with-millis pattern and raised TypeError: expected string or bytes-like object, got 'float'.
Cause 3 — execution error was 'StepFunctions.AWSStepFunctionsException', expected 'StepFunctions.InvalidArnException'.
Cause 4 — expected Execution members {Id, Input, Name, RoleArn, StartTime}; got {Id, Input, StartTime, Name, RoleArn, RedriveCount}.

## Steps to Reproduce
1. Cause 1: create a child EXPRESS state machine and a parent whose role policy allows states:StartSyncExecution on it; give the parent a Task with Resource arn:aws:states:::states:startExecution.sync and StartExecution the parent.
2. Cause 2: a Task with Resource arn:aws:states:::aws-sdk:sfn:startExecution followed by aws-sdk:sfn:describeExecution; inspect the StartDate member of the task result (number vs ISO-8601 string).
3. Cause 3: the same sync task with StateMachineArn set to a non-ARN string; read the task error name.
4. Cause 4: a sync Task whose Parameters reference $$.Execution.Input.<absent> and read the quoted context object in the DescribeExecution cause.
