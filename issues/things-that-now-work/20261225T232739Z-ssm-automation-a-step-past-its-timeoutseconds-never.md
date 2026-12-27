Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out ssm.rate-control-automation-with-a-timed-out-child-ends-failed ssm.rate-control-target-parameter-the-runbook-lacks-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out|_settle#11|AssertionError|raise AssertionError(
Issue-Key: ssm.rate-control-automation-with-a-timed-out-child-ends-failed|_settle#8|AssertionError|raise AssertionError(f"parent execution not terminal at the deadline: {rows!r}")
Issue-Key: ssm.rate-control-target-parameter-the-runbook-lacks-rejected|_settled_parent#10|AssertionError|raise AssertionError(f"control run not terminal at the deadline: {states!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: f48cc3fb449121217109e25be7c2d1ae55f4944d

# ssm Automation: a step past its timeoutSeconds never ends the execution TimedOut, and rate-control starts resolve no targets and never settle (2 causes)

> _Note: this issue was identified against the code base at commit `f48cc3fb449121217109e25be7c2d1ae55f4944d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Two net-new root causes in the SSM Automation execution engine, both observed through the front door by behavioural checks that poll a started execution until it reaches a terminal status and both reporting it still 'Pending'.

Neither cause is carried by the open report 20261218T090000Z-ssm-automation-five-behavioural-checks-still-report-a-started-execution-pending.md: that issue's Issue-Trace-Ids name five OTHER checks (typed step outputs, parameter character bounds, runbook version selection, step maxAttempts, string-list item bounds) and none of the three keys below, so these are not covered by it. The symptom wording overlaps (an execution reported 'Pending' at the poll deadline), and that report's own notes say the plane settles through the front door for a plain wait and for an aws:executeAwsApi step, so the two shapes below — a step OVER its timeoutSeconds, and a rate-control fan-out — are the parts of the engine that remain unexercised by its internal tests and are what these keys add.

Cause 1 of 2: a step that outlives its timeoutSeconds never ends the step or the execution TimedOut; the execution never leaves Pending.
Failing check id: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out
AWS: recorded behaviour only for the timing; the model states the vocabulary. Smithy: StartAutomationExecution output AutomationExecutionId (@length 36) and GetAutomationExecution.AutomationExecution.AutomationExecutionStatus is enum AutomationExecutionStatus with values Pending, InProgress, Waiting, Success, TimedOut, Cancelling, Cancelled, Failed, ... A schemaVersion 0.3 runbook whose single aws:sleep step carries timeoutSeconds: N and is given a Duration longer than N runs under the default Abort timeout behaviour: the step ends StepStatus 'TimedOut', the whole execution ends AutomationExecutionStatus 'TimedOut', and DescribeAutomationExecutions filtered by ExecutionId reports the same 'TimedOut'. The same runbook given a Duration shorter than N ends 'Success'. The step-level timeout is the runbook's own timeoutSeconds value, not a service default.
Emulator: both executions started from that runbook (the short pause and the long pause) are still reported with AutomationExecutionStatus 'Pending' by GetAutomationExecution for the whole of the check's wait, so neither the Success case nor the TimedOut case is ever reached (`AssertionError: execution still 'Pending' at the deadline`). timeoutSeconds on a step is therefore not enforced at all, and no terminal status is ever published for such a runbook.
Why: a client that starts an Automation and polls GetAutomationExecution/DescribeAutomationExecutions for a terminal status hangs forever instead of seeing 'TimedOut'; runbooks that rely on a bounded step to abort a hung action never abort, and anything branching on StepStatus 'TimedOut' or on the execution's terminal status never runs.
Fix: the Automation execution engine's step-clock — the component that materialises due steps and settles an execution — must honour a step's timeoutSeconds by ending that step 'TimedOut' and the execution 'TimedOut' under the default Abort behaviour, and must publish that status to both GetAutomationExecution and DescribeAutomationExecutions.

Cause 2 of 2: a rate-control start (TargetParameterName + Targets) resolves no target values, spawns no child executions and never settles its parent.
Failing check ids: ssm.rate-control-automation-with-a-timed-out-child-ends-failed, ssm.rate-control-target-parameter-the-runbook-lacks-rejected
AWS: recorded behaviour only. Smithy: StartAutomationExecution.TargetParameterName (@length 1-50), Targets (AutomationTargets, @length 0-1), MaxConcurrency (pattern ^([1-9][0-9]*|[1-9][0-9]%|[1-9]%|100%)$), MaxErrors; AutomationExecutionMetadata/AutomationExecution carry ResolvedTargets{ParameterValues, Truncated} documented as "A list of parameter values sent to targets that resolved during the Automation execution". A start naming TargetParameterName with Targets Key 'ParameterValues' fans out one CHILD execution per value: ResolvedTargets.ParameterValues is populated with the resolved values, DescribeAutomationExecutions filtered by ParentExecutionId lists one child per value, each child keeps its own terminal status, and the parent reaches a terminal status — 'Failed' when a child ends TimedOut under MaxErrors=1, 'Success' when the single child succeeds. GetAutomationExecution and DescribeAutomationExecutions must agree on that parent status.
Emulator: the parent is reported indefinitely as AutomationExecutionStatus 'Pending' with ResolvedTargets {'ParameterValues': [], 'Truncated': False} even though Targets carried Key 'ParameterValues' with values ['PT1S','PT60S'], and no child is listed for the ParentExecutionId filter, so no child terminal status exists to roll up (`AssertionError: parent execution not terminal at the deadline`). The single-value control start of the second check likewise never settles (`AssertionError: control run not terminal at the deadline`, both listed runs 'Pending'). The refusal half of that check passes, so only the fan-out and settlement are wrong, not the validation.
Why: a client running an Automation at scale gets an execution id it can never resolve: no per-value child appears, ResolvedTargets stays empty so the caller cannot tell which values ran, and the parent's roll-up ('Failed' when any child times out within MaxErrors) never happens, so error budgets and MaxConcurrency behaviour are unobservable and any wait-for-completion loop hangs.
Why (shared): both causes leave callers polling a non-terminal execution forever rather than returning a wrong value, which is the worst shape for an SDK waiter.
Fix: the rate-control path of the StartAutomationExecution handler and the Automation engine's state — resolve Targets/TargetParameterName into ResolvedTargets.ParameterValues, create one child execution per resolved value under MaxConcurrency, link each child by ParentAutomationExecutionId so the ParentExecutionId filter finds it, and roll the children's terminal statuses up into the parent's terminal status consistently across GetAutomationExecution and DescribeAutomationExecutions.
Traces: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out (cause 1); ssm.rate-control-automation-with-a-timed-out-child-ends-failed and ssm.rate-control-target-parameter-the-runbook-lacks-rejected (cause 2).

## Evidence
Cause 1 — check ssm.automation-step-past-its-timeout-ends-the-execution-timed-out:
  Expected (AWS): the runbook {schemaVersion 0.3, one step 'HoldOn', action aws:sleep, timeoutSeconds 10, inputs.Duration = {{Pause}}} started with Pause=PT1S ends AutomationExecutionStatus 'Success' with StepStatus 'Success'; started with Pause=PT90S it ends AutomationExecutionStatus 'TimedOut' with StepStatus 'TimedOut', and DescribeAutomationExecutions filtered by ExecutionId reports ['TimedOut'].
  Actual (emulator): GetAutomationExecution keeps reporting AutomationExecutionStatus 'Pending' for the whole poll window for the PT1S execution; the check fails at its deadline with `AssertionError: execution still 'Pending' at the deadline`. The PT90S/TimedOut half is never reached.

Cause 2 — check ssm.rate-control-automation-with-a-timed-out-child-ends-failed:
  Expected (AWS): StartAutomationExecution(DocumentName=<runbook>, TargetParameterName='Pause', Targets=[{Key:'ParameterValues', Values:['PT1S','PT60S']}], MaxConcurrency='2', MaxErrors='1') yields a parent whose ResolvedTargets.ParameterValues lists the resolved values, two children (Pause=PT1S -> 'Success', Pause=PT60S -> 'TimedOut' under the step's 10 s timeoutSeconds) listed by the ParentExecutionId filter, and a parent AutomationExecutionStatus 'Failed' reported identically by GetAutomationExecution and DescribeAutomationExecutions.
  Actual (emulator): DescribeAutomationExecutions filtered by ExecutionId returns one row for the parent, held at AutomationExecutionStatus 'Pending' with 'ResolvedTargets': {'ParameterValues': [], 'Truncated': False}, 'Mode': 'Auto', 'TargetParameterName': 'Pause', 'MaxConcurrency': '2', 'MaxErrors': '1', 'AutomationType': 'Local'; no child rows exist. Failure: `AssertionError: parent execution not terminal at the deadline: [{... 'AutomationExecutionStatus': 'Pending', 'ResolvedTargets': {'ParameterValues': [], 'Truncated': False} ...}]`. (The execution id and document name in that row are per-run values, not requirements.)

Cause 2 — check ssm.rate-control-target-parameter-the-runbook-lacks-rejected:
  The refusal half MATCHES: a start whose TargetParameterName ('Interval') is not declared by the runbook is refused with code 'InvalidAutomationExecutionParametersException' and message 'Undefined execution inputs: [Interval].' — fixed text 'Undefined execution inputs: [' + the undeclared parameter name(s) from the request + '].'
  Expected (AWS) for the control start naming the declared parameter 'Pause' with one value: the parent ends 'Success' with exactly one child ending 'Success' and no stray runs of the runbook.
  Actual (emulator): both listed runs of the runbook stay 'Pending' for the whole poll window: `AssertionError: control run not terminal at the deadline: {'<id>': 'Pending', '<id>': 'Pending'}`.

## Steps to Reproduce
Cause 1:
1. CreateDocument(DocumentType='Automation', DocumentFormat='JSON') with content {"schemaVersion":"0.3","parameters":{"Pause":{"type":"String"}},"mainSteps":[{"name":"HoldOn","action":"aws:sleep","timeoutSeconds":10,"inputs":{"Duration":"{{ Pause }}"}}]}.
2. StartAutomationExecution(DocumentName=<name>, Parameters={'Pause':['PT1S']}) and poll GetAutomationExecution: AWS reaches 'Success' in seconds; the emulator stays 'Pending'.
3. StartAutomationExecution(DocumentName=<name>, Parameters={'Pause':['PT90S']}) and poll: AWS reaches AutomationExecutionStatus 'TimedOut' with the step's StepStatus 'TimedOut' (DescribeAutomationStepExecutions) and DescribeAutomationExecutions filtered by ExecutionId reports 'TimedOut'.
4. Replay check ssm.automation-step-past-its-timeout-ends-the-execution-timed-out.

Cause 2:
1. CreateDocument the same shape of runbook (single aws:sleep step reading {{ Pause }}, timeoutSeconds 10).
2. StartAutomationExecution(DocumentName=<name>, TargetParameterName='Pause', Targets=[{'Key':'ParameterValues','Values':['PT1S','PT60S']}], MaxConcurrency='2', MaxErrors='1').
3. Poll DescribeAutomationExecutions with Filters=[{'Key':'ExecutionId','Values':[<parent>]}]: AWS populates ResolvedTargets.ParameterValues and settles the parent 'Failed'; the emulator holds it 'Pending' with ResolvedTargets.ParameterValues == [].
4. DescribeAutomationExecutions with Filters=[{'Key':'ParentExecutionId','Values':[<parent>]}]: AWS lists one child per resolved value with its own terminal status ('Success' for PT1S, 'TimedOut' for PT60S); the emulator lists none.
5. Repeat with a single value and MaxErrors='0' for the Success roll-up, and replay checks ssm.rate-control-automation-with-a-timed-out-child-ends-failed and ssm.rate-control-target-parameter-the-runbook-lacks-rejected.
