Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded stepfunctions.start-execution-sync-report-members-and-epoch-dates stepfunctions.map-itemselector-invalid-context-path-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded|run#20|AssertionError|assert set(child) == _DESCRIBE_MEMBERS, (
Issue-Key: stepfunctions.start-execution-sync-report-members-and-epoch-dates|run#21|AssertionError|assert set(exp1) == _REPORT_EXPRESS, f"Express .sync report keys were {sorted(exp1)!r}"
Issue-Key: stepfunctions.map-itemselector-invalid-context-path-rejected|run#22|AssertionError|assert bad.get("cause") == expected_cause, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 82902cd86b2716e5c1975167976af1eba9b88abe

# stepfunctions: 3 causes — SDK describeExecution task result carries TraceHeader with tracing disabled, startExecution.sync on an EXPRESS child carries BillingDetails, and the States.Runtime cause serialises the Execution context object with its members out of order

> _Note: this issue was identified against the code base at commit `82902cd86b2716e5c1975167976af1eba9b88abe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExecution

## Description
Three independent net-new defects in the Step Functions emulator, all grounded in failing behavioral checks. None of them is covered by an open issue: the closest open items (20261217T075200Z-stepfunctions-9-causes-states-datalimitexceeded-is-not-catchable.md and 20261217T075200Z-stepfunctions-10-causes-in-intrinsic-function-and-payload.md) are about catchability/retry validation and intrinsic-function evaluation, not about the members of SDK/optimized integration task results or the text of the context-object dump.

Cause 1 of 3: the aws-sdk:sfn:describeExecution task result includes TraceHeader for an execution whose state machine has X-Ray tracing disabled.
AWS: Smithy — DescribeExecution output member `traceHeader` (target TraceHeader, @length 0..256, pattern ^\p{ASCII}*$) is OPTIONAL and is only present when the execution actually has an X-Ray trace, i.e. when the state machine was created with tracingConfiguration.enabled=true or a trace header was supplied on StartExecution. For a child created with no tracingConfiguration and started by the aws-sdk:sfn:startExecution integration, AWS omits traceHeader entirely, so the PascalCase task-result object has exactly the members ExecutionArn, Input, InputDetails, Name, Output, OutputDetails, RedriveCount, RedriveStatus, RedriveStatusReason, StartDate, StateMachineArn, Status, StopDate (recorded behavior for the absent-member set).
Emulator: the same task result carries one extra member, TraceHeader, giving ExecutionArn, Input, InputDetails, Name, Output, OutputDetails, RedriveCount, RedriveStatus, RedriveStatusReason, StartDate, StateMachineArn, Status, StopDate, TraceHeader — i.e. traceHeader is populated unconditionally rather than only for traced executions.
Why: a client that keys off the presence of TraceHeader to decide whether an execution is traced (or that round-trips the describe result into X-Ray) concludes every execution is traced and will chase a trace id that corresponds to no segment; strict result-shape comparisons against AWS also break.
Fix: the DescribeExecution handler's response serialization (and the state it reads) must only emit traceHeader when the execution has a trace header recorded — tracing enabled on the state machine or a trace header passed at start — and omit the member otherwise.
Traces: stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded.

Cause 2 of 3: the arn:aws:states:::states:startExecution.sync task result for an EXPRESS child carries BillingDetails.
AWS: the .sync report that the optimized states:startExecution.sync integration places in the task output is the DescribeExecution-shaped report; for an EXPRESS child it has exactly ExecutionArn, Input, InputDetails, Name, Output, OutputDetails, StartDate, StateMachineArn, Status, StopDate (no Redrive* members, because express runs are not redrivable, and no BillingDetails), while the STANDARD child's report adds RedriveCount, RedriveStatus and RedriveStatusReason. Smithy: `billingDetails` exists only on StartSyncExecutionOutput (the direct StartSyncExecution API), not on DescribeExecutionOutput, and is not part of the .sync integration report (recorded behavior for its absence).
Emulator: the EXPRESS .sync report has an extra BillingDetails member — keys were ['BillingDetails', 'ExecutionArn', 'Input', 'InputDetails', 'Name', 'Output', 'OutputDetails', 'StartDate', 'StateMachineArn', 'Status', 'StopDate']. The STANDARD legs of the same check matched, so the defect is confined to the express path's report assembly.
Why: a client whose downstream ResultSelector/Choice or schema validation enumerates the .sync report members sees a member AWS never sends; code that treats BillingDetails as proof it called StartSyncExecution directly (and bills/metering off it) is misled.
Fix: the states:startExecution.sync integration's report builder for EXPRESS children — it is reusing the StartSyncExecution response shape instead of projecting the DescribeExecution-shaped report, so billingDetails leaks through.
Traces: stepfunctions.start-execution-sync-report-members-and-epoch-dates.

Cause 3 of 3: the States.Runtime failure cause for an unresolvable context-object path serialises the Execution context object with its members in the wrong order.
AWS: when a Map ItemSelector (or any payload template) names a context path that does not exist, the execution fails with error States.Runtime and a cause whose fixed text is "An error occurred while executing the state '<StateName>' (entered at the event id #<EventId>). The JSONPath '<Path>' specified for the field '<Field>' could not be found in the input '<ContextObjectJson>'" — the variable parts being the state name, the entering event id, the offending path and field name from the definition, and the JSON text of the context object as the service renders it. In that rendering the Execution object's members appear in the order Id, Input, StartTime, Name, RoleArn, RedriveCount (recorded behavior; the ordering is part of the message text a client sees).
Emulator: the error name States.Runtime and every other part of the message match, but the embedded context object renders Execution as Id, Input, Name, RoleArn, StartTime, RedriveCount — StartTime is emitted after RoleArn instead of directly after Input. The difference is structural member ordering, not a per-run value: the ids, names and timestamps in the two strings are identical.
Why: the cause is the only machine-readable record of which context path failed; a client that compares, fingerprints or re-parses the cause text (or asserts on it in its own tests) against AWS sees a mismatch on every such failure, and tooling that diffs causes across environments reports spurious drift.
Fix: the context-object serializer used when building the States.Runtime path-resolution cause (and anywhere else the context object is rendered to text) must emit the Execution members in AWS's order Id, Input, StartTime, Name, RoleArn, RedriveCount.
Traces: stepfunctions.map-itemselector-invalid-context-path-rejected.

## Evidence
Cause 1 — check stepfunctions.sdk-start-then-describe-poll-loop-reads-child-succeeded:
  AssertionError: describeExecution task result members were ['ExecutionArn', 'Input', 'InputDetails', 'Name', 'Output', 'OutputDetails', 'RedriveCount', 'RedriveStatus', 'RedriveStatusReason', 'StartDate', 'StateMachineArn', 'Status', 'StopDate', 'TraceHeader'], expected ['ExecutionArn', 'Input', 'InputDetails', 'Name', 'Output', 'OutputDetails', 'RedriveCount', 'RedriveStatus', 'RedriveStatusReason', 'StartDate', 'StateMachineArn', 'Status', 'StopDate']
  The child state machine is created with type=STANDARD and no tracingConfiguration, and is started through arn:aws:states:::aws-sdk:sfn:startExecution, so no trace exists.

Cause 2 — check stepfunctions.start-execution-sync-report-members-and-epoch-dates:
  AssertionError: Express .sync report keys were ['BillingDetails', 'ExecutionArn', 'Input', 'InputDetails', 'Name', 'Output', 'OutputDetails', 'StartDate', 'StateMachineArn', 'Status', 'StopDate']
  Expected (AWS): {ExecutionArn, Input, InputDetails, Name, Output, OutputDetails, StartDate, StateMachineArn, Status, StopDate}. The two STANDARD .sync / .sync:2 reports in the same execution asserted first and matched.

Cause 3 — check stepfunctions.map-itemselector-invalid-context-path-rejected (error name States.Runtime matched; only the cause text differs):
  expected cause ... could not be found in the input '{"Execution":{"Id":...,"Input":{...},"StartTime":"...","Name":"...","RoleArn":"...","RedriveCount":0}, ...}'
  got cause      ... could not be found in the input '{"Execution":{"Id":...,"Input":{...},"Name":"...","RoleArn":"...","StartTime":"...","RedriveCount":0}, ...}'
  Expected member order: Id, Input, StartTime, Name, RoleArn, RedriveCount. Emulator order: Id, Input, Name, RoleArn, StartTime, RedriveCount. All values are equal in both strings.

## Steps to Reproduce
Cause 1: create a STANDARD state machine with a single Pass state and NO tracingConfiguration (tracing disabled). Create a parent STANDARD machine whose first Task is arn:aws:states:::aws-sdk:sfn:startExecution with Parameters {"StateMachineArn": <child>}, then a Wait, then a Task arn:aws:states:::aws-sdk:sfn:describeExecution with Parameters {"ExecutionArn.$": "$.started.ExecutionArn"}. Start the parent and read the describeExecution task result from the execution output: it contains TraceHeader, which AWS omits.

Cause 2: create one STANDARD and one EXPRESS state machine. From a parent STANDARD machine, invoke arn:aws:states:::states:startExecution.sync against the EXPRESS child (and the STANDARD child as control). Read the TaskSucceeded output for the express leg: it contains BillingDetails in addition to the ten report members AWS returns.

Cause 3: create a STANDARD state machine with a Map state whose ItemSelector contains "bad.$": "$$.Map.Item.Invalid". Start an execution; DescribeExecution reports status FAILED with error States.Runtime. Compare the cause string with AWS's: the embedded context-object JSON renders Execution.StartTime after RoleArn instead of immediately after Input.
