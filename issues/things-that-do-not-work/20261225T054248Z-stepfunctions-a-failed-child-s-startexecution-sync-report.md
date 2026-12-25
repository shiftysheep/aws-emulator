Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.start-execution-sync-report-members-and-epoch-dates
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.start-execution-sync-report-members-and-epoch-dates|run#38|AssertionError|assert set(report) == _REPORT_FAILED, f"failed child report keys were {sorted(report)!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: e2a94c5b042b6dfddf3b18a8159883cc1c5a9a45

# stepfunctions: a failed child's startExecution.sync report omits Input and InputDetails from the TaskFailed cause

> _Note: this issue was identified against the code base at commit `e2a94c5b042b6dfddf3b18a8159883cc1c5a9a45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
One net-new root cause in the Step Functions nested-execution (`arn:aws:states:::states:startExecution.sync`) task reporting path.

Cause 1 of 1: when the child execution started by a `startExecution.sync` Task FAILS, the report the service serialises into the TaskFailed event's `cause` (and into the parent's ExecutionFailed `cause`) is missing the `Input` and `InputDetails` members. Failing check ids: stepfunctions.start-execution-sync-report-members-and-epoch-dates.

AWS: the `.sync` integration's task result/cause is a PascalCase projection of the child execution as DescribeExecution reads it. Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): DescribeExecutionOutput members `input` (SensitiveData, @length 0-262144), `inputDetails` (CloudWatchEventsExecutionDataDetails), `output`, `outputDetails`, `error` (SensitiveError), `cause` (SensitiveCause), `redriveCount`, `redriveStatus`, `redriveStatusReason`. A FAILED child's report therefore carries exactly the member set {Cause, Error, ExecutionArn, Input, InputDetails, Name, RedriveCount, RedriveStatus, StartDate, StateMachineArn, Status, StopDate} — `Output`/`OutputDetails` are absent because a failed execution produced no output, but `Input`/`InputDetails` are always present (the input is what was handed to the child, and `InputDetails` is `{"Included": true}`). `RedriveStatusReason` is absent for a FAILED (redrivable) child, which the emulator gets right.

Emulator: the same member set minus `Input` and `InputDetails` — the replay observed the failed-child report keys as ['Cause', 'Error', 'ExecutionArn', 'Name', 'RedriveCount', 'RedriveStatus', 'StartDate', 'StateMachineArn', 'Status', 'StopDate']. The SUCCEEDED-child reports in the same check (Standard `.sync`, Express `.sync`, Standard `.sync:2`) all carry `Input`/`InputDetails` correctly, so the omission is specific to the failure branch that builds the cause document.

Why: a client that inspects the TaskFailed/ExecutionFailed `cause` of a `.sync` nested execution to recover what input the failed child was given — the standard way to retry or route a failed child without a second DescribeExecution round-trip — reads no `Input` at all. A `json.loads(cause)["Input"]` raises KeyError against the emulator where it succeeds against AWS, and any Catch/Choice logic or downstream consumer keyed on `InputDetails.Included` sees the member missing rather than `{"Included": true}`.

Fix: the nested-execution (`states:startExecution.sync` / `.sync:2`) task's failure-path report builder in the Step Functions service — the code that projects the terminal child execution into the TaskFailed `cause` document must populate `Input` and `InputDetails` from the child's recorded input on the FAILED branch exactly as it already does on the SUCCEEDED branch, with `InputDetails` = {"Included": true}.

Traces: stepfunctions.start-execution-sync-report-members-and-epoch-dates — parent state machine with a single Task `{"Resource": "arn:aws:states:::states:startExecution.sync", "Parameters": {"StateMachineArn": <failing child>, "Input": {"from": "parent"}}}` whose child is a Fail state (Error "ChildErr", Cause "child cause").

## Evidence
Check stepfunctions.start-execution-sync-report-members-and-epoch-dates, assertion `set(report) == _REPORT_FAILED` on the TaskFailed event's parsed `cause`.

Expected member set (AWS, per DescribeExecutionOutput projected to PascalCase):
  {Cause, Error, ExecutionArn, Input, InputDetails, Name, RedriveCount, RedriveStatus, StartDate, StateMachineArn, Status, StopDate}

Actual (emulator):
  ['Cause', 'Error', 'ExecutionArn', 'Name', 'RedriveCount', 'RedriveStatus', 'StartDate', 'StateMachineArn', 'Status', 'StopDate']

Delta: `Input` and `InputDetails` missing. AssertionError raised: "failed child report keys were ['Cause', 'Error', 'ExecutionArn', 'Name', 'RedriveCount', 'RedriveStatus', 'StartDate', 'StateMachineArn', 'Status', 'StopDate']".

The check's later assertions that the emulator never reached would also require `report["InputDetails"] == {"Included": True}`. The SUCCEEDED-child assertions earlier in the same check passed, so `Input`/`InputDetails` are emitted on the success path and only dropped on the failure path. No status code or error code diverges here: the parent correctly ends FAILED with error States.TaskFailed and the TaskFailed details correctly report resourceType "states", resource "startExecution.sync", error "States.TaskFailed"; only the `cause` document's member set diverges.

## Steps to Reproduce
1. Create an IAM role trusted by states.amazonaws.com allowing states:StartExecution, states:DescribeExecution, states:StopExecution and the StepFunctionsGetEventsForStepFunctionsExecutionRule events:PutRule/PutTargets/DescribeRule.
2. CreateStateMachine (STANDARD) for the child: {"StartAt": "Stop", "States": {"Stop": {"Type": "Fail", "Error": "ChildErr", "Cause": "child cause"}}}.
3. CreateStateMachine (STANDARD) for the parent with one Task: {"StartAt": "F", "States": {"F": {"Type": "Task", "Resource": "arn:aws:states:::states:startExecution.sync", "ResultPath": null, "Parameters": {"StateMachineArn": "<child arn>", "Input": {"from": "parent"}}, "End": true}}}.
4. StartExecution on the parent with input {} and poll DescribeExecution until status != RUNNING; it ends FAILED with error States.TaskFailed.
5. GetExecutionHistory on the parent and take the single TaskFailed event; json.loads its taskFailedEventDetails.cause.
6. Observe the parsed report has no `Input` and no `InputDetails` key. AWS returns both, with InputDetails == {"Included": true} and Input carrying the child's input.
