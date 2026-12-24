Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: swf.idle-long-polls-answer-empty-tasks-without-token swf.start-child-workflow-id-with-colon-or-slash-starts-child
Issue-Shape-Id: com.amazonaws.swf#SimpleWorkflowService
Issue-Key: swf.idle-long-polls-answer-empty-tasks-without-token|run#14|AssertionError|assert body == {"previousStartedEventId": 0, "startedEventId": 0}, (
Issue-Key: swf|RespondDecisionTaskCompleted|ValidationException
Issue-Finder-Service: com.amazonaws.swf#SimpleWorkflowService
Issue-Trace-Services: com.amazonaws.swf#SimpleWorkflowService
Issue-Commit: cef82a04a261a93e2c890591c06e11b8c20862ea

# swf: idle poll answers carry taskToken "" and events [] that AWS omits, and a StartChildWorkflowExecution decision whose workflowId holds ':' or '/' is refused with an unmodeled ValidationException

> _Note: this issue was identified against the code base at commit `cef82a04a261a93e2c890591c06e11b8c20862ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RespondDecisionTaskCompleted

## Description
Two distinct root causes in the SWF emulator, both reached after the emulator answered (no stub, no bootstrap gap). This issue bundles 2 causes; both must be closed before submitting.

Cause 1 of 2 — the EMPTY long-poll answer serializes members AWS leaves out of the body (operations PollForDecisionTask and PollForActivityTask). Failing check ids for this cause: swf.idle-long-polls-answer-empty-tasks-without-token.
AWS: Smithy (com.amazonaws.swf) DecisionTask members taskToken (TaskToken, @length 1..1024, required), startedEventId (EventId, default 0, required), previousStartedEventId (EventId, default 0), events (HistoryEventList, required); ActivityTask members taskToken (required), startedEventId (required), activityId, activityType, workflowExecution. The PollForDecisionTask doc: "If no decision task is available in the specified task list before the timeout of 60 seconds expires, an empty result is returned. An empty result, in this context, means that a DecisionTask is returned, but that the value of taskToken is an empty string." Recorded behavior: an idle decision poll is held ~60 s and then answers HTTP 200 with the JSON body containing ONLY the two zero event ids — {"previousStartedEventId": 0, "startedEventId": 0} — i.e. taskToken and events are NOT serialized at all (botocore therefore decodes no taskToken key); an idle activity poll answers HTTP 200 with ONLY {"startedEventId": 0}.
Emulator: the idle decision poll answers 200 with the body {"taskToken": "", "startedEventId": 0, "events": [], "previousStartedEventId": 0} — a zero-length taskToken member and an empty events list that AWS omits. The check asserts on the raw undecoded body and fails: AssertionError: the idle decision poll answered body {'taskToken': '', 'startedEventId': 0, 'events': [], 'previousStartedEventId': 0}, expected only the two zero event ids. (Fixed text of that assertion is the sentence; the body dict is the value under test.) The activity-poll half of the check is blocked behind the same defect and must answer only {"startedEventId": 0}.
Why: a decider or worker that distinguishes an idle poll from a handed-out task by the PRESENCE of taskToken (the documented and recorded discriminator — `if "taskToken" in answer`) treats every idle poll as a real task against this emulator, then responds against an empty-string token; and a client comparing the decoded member set to AWS's sees members AWS never sends. The emitted zero-length taskToken also violates the member's own @length(min 1).
Fix: the empty-result path of the PollForDecisionTask handler and its PollForActivityTask twin, and the output serializer that writes them — services/service-com-amazonaws-swf-simpleworkflowservice/src/ops/poll_for_decision_task.rs (empty_decision_task(), lines ~548-568, returned at lines ~258 and ~305) and the corresponding empty answer in src/ops/poll_for_activity_task.rs: the idle answer must leave taskToken and events ABSENT on the wire, as it already correctly leaves workflowExecution/workflowType absent, rather than zero-filling required members.
Traces: swf.idle-long-polls-answer-empty-tasks-without-token.

Cause 2 of 2 — RespondDecisionTaskCompleted refuses a StartChildWorkflowExecution decision whose workflowId contains ':' or '/' (operation RespondDecisionTaskCompleted). Failing check ids for this cause: swf.start-child-workflow-id-with-colon-or-slash-starts-child.
AWS: recorded behavior — a RespondDecisionTaskCompleted carrying one StartChildWorkflowExecution decision whose startChildWorkflowExecutionDecisionAttributes.workflowId holds a ':' (e.g. a run-generated id ending in ":1") or a '/' is ACCEPTED: the call answers HTTP 200 with the modeled empty output, the parent history then records StartChildWorkflowExecutionInitiated followed by ChildWorkflowExecutionStarted naming that exact workflowId, and DescribeWorkflowExecution on the child returns it OPEN with the parent set. No StartChildWorkflowExecutionFailed is recorded. The Smithy model carries the prose restriction on that member ("The specified string must not contain a : (colon), / (slash), | (vertical bar), or any control characters ... Also, it must not be the literal string arn") but models NO ValidationException on RespondDecisionTaskCompleted at all — its only modeled errors are OperationNotPermittedFault and UnknownResourceFault — and the recording shows the restriction is not enforced for a child decision's workflowId. SWF reports a decision it cannot apply as a *Failed event in the history with a modeled cause, not as a synchronous error on the respond call.
Emulator: the call is refused with HTTP 400 ValidationException and the message "decisions[0].startChildWorkflowExecutionDecisionAttributes.workflowId must not contain ':' (a colon, slash, vertical bar or control character), got \"<the submitted workflowId>\"" (fixed text: `decisions[<n>].startChildWorkflowExecutionDecisionAttributes.workflowId must not contain ... `; variable parts: the decision index, the offending character and the submitted workflowId — in the recording the id was a per-run generated name ending in ":1", which is a value, not part of the template). botocore raises: ClientError: An error occurred (ValidationException) when calling the RespondDecisionTaskCompleted operation: ... No child is initiated and the parent history stays empty of the child events.
Why: a decider that mints child workflow ids embedding a ':' or '/' separator — a common convention for namespaced/sharded child ids, and one AWS accepts — cannot start any child against this emulator; the whole decision is rejected with an error code the operation does not model, so the decider's error handling has no branch for it and the parent run stalls, where on AWS the child starts and the parent history advances.
Fix: the decision validation of the RespondDecisionTaskCompleted handler — services/service-com-amazonaws-swf-simpleworkflowservice/src/ops/respond_decision_task_completed.rs line ~764 applies crate::state::validate_name to startChildWorkflowExecutionDecisionAttributes.workflowId; that character check must not refuse a child decision's workflowId (and the operation must not answer an unmodeled ValidationException), leaving the handler to initiate and start the child as the accepted path already does at line ~1173.
Traces: swf.start-child-workflow-id-with-colon-or-slash-starts-child.

Neither cause is covered by the one open SWF issue, 20261127T131402Z-swf-a-run-s-initial-decision-task-is.md: that issue is about the first decision task of a started run never being handed out (its replay key list names four other checks). Cause 1 here is about which members the EMPTY answer puts on the wire when a list genuinely holds no task, and Cause 2 is a synchronous refusal of a decision by a decider that did receive its task.

## Evidence
Cause 1 (swf.idle-long-polls-answer-empty-tasks-without-token):
  Expected (AWS, recorded): PollForDecisionTask on an idle task list -> held >= ~60 s, HTTP 200, raw JSON body exactly {"previousStartedEventId": 0, "startedEventId": 0}; decoded members (excluding ResponseMetadata) exactly {previousStartedEventId: 0, startedEventId: 0}. PollForActivityTask on an idle task list -> HTTP 200, raw body exactly {"startedEventId": 0}.
  Actual (emulator): HTTP 200 with raw body {"taskToken": "", "startedEventId": 0, "events": [], "previousStartedEventId": 0}.
  Harness assertion, verbatim: AssertionError: the idle decision poll answered body {'taskToken': '', 'startedEventId': 0, 'events': [], 'previousStartedEventId': 0}, expected only the two zero event ids

Cause 2 (swf.start-child-workflow-id-with-colon-or-slash-starts-child):
  Expected (AWS, recorded): RespondDecisionTaskCompleted(taskToken=<parent decision task>, decisions=[{decisionType: StartChildWorkflowExecution, startChildWorkflowExecutionDecisionAttributes: {workflowType: <child type>, workflowId: "<name>:1", childPolicy: TERMINATE, tagList: [orders]}}]) -> HTTP 200, empty body; parent history then holds StartChildWorkflowExecutionInitiated (workflowId == the submitted id) and ChildWorkflowExecutionStarted (initiatedEventId == the initiated event's eventId), no StartChildWorkflowExecutionFailed; DescribeWorkflowExecution(child) -> executionStatus OPEN, parent == the parent execution. Same for a workflowId containing '/'.
  Actual (emulator): HTTP 400 ValidationException, message "decisions[0].startChildWorkflowExecutionDecisionAttributes.workflowId must not contain ':' (a colon, slash, vertical bar or control character), got \"<submitted workflowId>\""; no child initiated. botocore: ClientError: An error occurred (ValidationException) when calling the RespondDecisionTaskCompleted operation: decisions[0].startChildWorkflowExecutionDecisionAttributes.workflowId must not contain ':' ...
  ValidationException is not a modeled error of RespondDecisionTaskCompleted (modeled: OperationNotPermittedFault, UnknownResourceFault).

## Steps to Reproduce
Cause 1:
1. RegisterDomain (or reuse) a REGISTERED domain D.
2. With a client whose read timeout is > 70 s and no retries, call PollForDecisionTask(domain=D, taskList={name: L}) for a task-list name L that has never had work queued.
3. Observe the call is held ~60 s and answers HTTP 200. Inspect the RAW response body (e.g. via a botocore after-call hook keeping http_response.content).
   Expected: {"previousStartedEventId": 0, "startedEventId": 0} — no taskToken, no events member.
   Actual: {"taskToken": "", "startedEventId": 0, "events": [], "previousStartedEventId": 0}.
4. Repeat with PollForActivityTask(domain=D, taskList={name: L2}) on an idle list.
   Expected: {"startedEventId": 0} only.

Cause 2:
1. In domain D, RegisterWorkflowType for a parent type P and a child type C (defaultTaskList set, defaultChildPolicy=TERMINATE, defaultTaskStartToCloseTimeout=60, defaultExecutionStartToCloseTimeout=600).
2. StartWorkflowExecution(domain=D, workflowId=<parent id>, workflowType=P, taskList={name: PL}).
3. PollForDecisionTask(domain=D, taskList={name: PL}) until a non-empty taskToken arrives.
4. RespondDecisionTaskCompleted(taskToken=<that token>, decisions=[{decisionType: "StartChildWorkflowExecution", startChildWorkflowExecutionDecisionAttributes: {workflowType: C, workflowId: "child-abc:1", childPolicy: "TERMINATE", tagList: ["orders"]}}]).
   Expected: HTTP 200; GetWorkflowExecutionHistory(domain=D, execution=<parent>) then shows StartChildWorkflowExecutionInitiated and ChildWorkflowExecutionStarted for workflowId "child-abc:1"; DescribeWorkflowExecution on the child reads OPEN with parent = the parent execution.
   Actual: HTTP 400 ValidationException refusing the colon in workflowId; nothing recorded in the parent history.
5. Repeat step 4 with workflowId "child-abc/b" — same refusal for the slash.
