Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__swf.swf-workflow-execution-started-event-reaches-the-rule-queue-with-the-workflow-id-and-type
Issue-Key: events__swf.swf-workflow-execution-started-event-reaches-the-rule-queue-with-the-workflow-id-and-type|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.swf#SimpleWorkflowService
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.swf#SimpleWorkflowService
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# events__swf: StartWorkflowExecution publishes no 'Simple Workflow Execution State Change' event to the EventBridge default bus, so default-bus rules on aws.swf never fire

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartWorkflowExecution

## Description
Cause 1 of 1: SWF does not emit workflow-execution state-change events onto the EventBridge default bus, so a default-bus rule matching source `aws.swf` never matches anything and its targets receive nothing.
  AWS:      recorded behavior only (the SWF Smithy model describes the API surface, not the event feed; reference: SWF developer guide "Amazon EventBridge events for Amazon SWF"). A successful StartWorkflowExecution puts an event on the caller's default event bus with envelope `source` = `aws.swf`, `detail-type` = `Simple Workflow Execution State Change`, `version` = `0`, `account` = the caller's account, `region` = the call's region, a non-empty `id`, an RFC3339 `time` ending in `Z`, and `resources` = [the domain ARN, `arn:<partition>:swf:<region>:<account>:/domain/<domain>`]. Its `detail` carries `eventType` = `WorkflowExecutionStarted`, `eventId` = 1, and `workflowExecutionDetail.executionInfo` with `execution` = {workflowId, runId} as returned by the start call, the `workflowType` {name, version} that was started, `executionStatus` = `OPEN`, no `closeStatus`, no `closeTimestamp`, and `cancelRequested` = false. A default-bus rule whose EventPattern selects that source/detail-type, with an SQS queue target that admits events.amazonaws.com, therefore receives one message per started execution.
  Emulator: the wiring phase succeeds — PutRule returns the expected rule ARN, PutTargets reports FailedEntryCount 0, and the queue policy is accepted — but after three StartWorkflowExecution triggers and a 60s poll window per trigger, the target queue held 0 messages of no source/detail-type at all. Nothing is published: this is not a pattern-matching or target-delivery divergence, the event is never produced.
  Why:      any client that drives automation off SWF lifecycle events — a rule that notifies, a Lambda or queue fed by `aws.swf` state changes, an audit/metrics pipeline — silently never runs against the emulator. There is no error to observe; the workflow starts normally and the downstream half of the integration is simply dead, which is far harder to diagnose than a refusal.
  Fix:      the SWF StartWorkflowExecution handler / the SWF execution-state transition path, which must publish a default-bus event to the EventBridge component on each workflow-execution state change (at minimum WorkflowExecutionStarted), with the envelope and detail shape above; the EventBridge side already routes and delivers correctly for this rule and target.
  Traces:   events__swf.swf-workflow-execution-started-event-reaches-the-rule-queue-with-the-workflow-id-and-type (failed in phase 2/3, trigger).

Note on service attribution: the suite lists this check under the combined heading `events__swf`; the defect is on the SWF side of that edge (event emission), while the EventBridge side of the check passed.

## Evidence
Check events__swf.swf-workflow-execution-started-event-reaches-the-rule-queue-with-the-workflow-id-and-type:
  phase 1/3 (wire) PASSED: PutRule returned the expected rule ARN, PutTargets returned FailedEntryCount 0, SQS queue policy allowing events.amazonaws.com set.
  phase 2/3 (trigger) FAILED:
    AssertionError: [phase 2/3 trigger] no 'Simple Workflow Execution State Change' event for this run reached the queue after 3 trigger(s); it held 0 message(s) of [], the last with detail []
  Expected: >=1 message on the target queue whose body has source 'aws.swf', detail-type 'Simple Workflow Execution State Change', detail.eventType 'WorkflowExecutionStarted', detail.workflowExecutionDetail.executionInfo.execution == the {workflowId, runId} StartWorkflowExecution returned, executionStatus 'OPEN'.
  Actual: zero messages of any source/detail-type ever arrived; the detail list was empty, so no aws.swf event was published at all.

## Steps to Reproduce
1. RegisterDomain (or UndeprecateDomain) a domain and RegisterWorkflowType in it.
2. CreateQueue an SQS queue and SetQueueAttributes with a Policy allowing Principal Service events.amazonaws.com the sqs:SendMessage action on the queue ARN, conditioned on aws:SourceArn = the rule ARN below.
3. events:PutRule on the default bus with EventPattern {"source":["aws.swf"],"detail-type":["Simple Workflow Execution State Change"],"detail":{"workflowExecutionDetail":{"executionInfo":{"workflowType":{"name":["<type>"]}}}}} and PutTargets with the queue ARN.
4. StartWorkflowExecution for that workflow type.
5. ReceiveMessage on the queue for up to ~60s. Expected: one message whose body is the Simple Workflow Execution State Change event for the started run. Actual: the queue stays empty across repeated triggers.
