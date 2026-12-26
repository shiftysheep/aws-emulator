Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-wait-step-past-its-timeout-ends-the-run-timed-out
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-wait-step-past-its-timeout-ends-the-run-timed-out|run#15|AssertionError|assert met_run["AutomationExecutionStatus"] == "Success", (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1cf5bc797aa7c95807f7f3adf7efaf68e19ab825

# ssm Automation: an aws:waitForAwsResourceProperty step whose DesiredValues are already satisfied still ends TimedOut instead of Success

> _Note: this issue was identified against the code base at commit `1cf5bc797aa7c95807f7f3adf7efaf68e19ab825`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Cause 1 of 1: the Automation action aws:waitForAwsResourceProperty never evaluates its PropertySelector/DesiredValues against the polled API response, so a wait whose condition is ALREADY true times out together with the run.

AWS: a 0.3-schema runbook step with action aws:waitForAwsResourceProperty polls the named API (here Service=ssm, Api=GetParameter, Name={{ Watched }}) and compares the value selected by PropertySelector ($.Parameter.Value) against DesiredValues (["ready"]). As soon as the selected value is one of the DesiredValues the step completes successfully; only when the step's timeoutSeconds (10 here) elapses without the value ever matching does the step and, because the step is critical, the whole execution end TimedOut. Smithy (com.amazonaws.ssm#AmazonSSM): AutomationExecution$AutomationExecutionStatus and StepExecution$StepStatus both target AutomationExecutionStatus, an enum whose members include Success and TimedOut; StepExecution carries TimeoutSeconds, ExecutionStartTime, ExecutionEndTime and Action (@pattern ^aws:[a-zA-Z]{3,40}$). So two runs of the SAME runbook must diverge purely on the watched parameter's value: the one pointed at a parameter already holding 'ready' must end Success, the one pointed at a parameter holding 'pending' must end TimedOut with its single step awaitReady TimedOut and an ExecutionEndTime - ExecutionStartTime of at least the stated 10 s; DescribeAutomationExecutions must then list only the timed-out run when filtered by ExecutionStatus=TimedOut.
Emulator: the satisfied run ends TimedOut as well. GetAutomationExecution for the execution started with Parameters={"Watched": [<parameter whose value is already 'ready'>]} reports AutomationExecutionStatus='TimedOut' where AWS reports 'Success' (check assertion: "the run whose parameter already read 'ready' ended 'TimedOut', expected 'Success'"). The desired-value comparison is therefore not performed at all — the step appears to wait out its timeoutSeconds unconditionally — which also makes the ExecutionStatus=TimedOut filter leg meaningless because both runs land in it.
Why: every runbook that gates on a resource reaching a state (aws:waitForAwsResourceProperty on instance state, parameter value, stack status, DB availability) fails even when the resource is already in that state. A client that composes a wait step ahead of its real work can never get past it: the run always ends TimedOut, the following steps never run, and the caller cannot distinguish a genuinely unmet condition from a wait that was never evaluated — the exact distinction this runbook's two executions exist to draw.
Fix: the SSM Automation step executor for the aws:waitForAwsResourceProperty action — the code that polls the step's Service/Api with the resolved inputs, applies PropertySelector to the response and tests membership in DesiredValues, and only on expiry of timeoutSeconds marks the step and the (critical) run TimedOut. The polled-value comparison must be the thing that ends the step, with the timeout as the fallback.
Traces: ssm.automation-wait-step-past-its-timeout-ends-the-run-timed-out.

Related but not covering: open issues 20261213T034626Z-ssm-automation-a-started-execution-never-leaves-pending.md and 20261218T090000Z-ssm-automation-five-behavioural-checks-still-report-a-started-execution-pending.md describe runs that never leave Pending; here the run DOES reach a terminal status, and the defect is that the terminal status is the wrong one because the wait predicate is never applied.

## Evidence
Failing check ssm.automation-wait-step-past-its-timeout-ends-the-run-timed-out, verdict [mismatch].

Expected (AWS): two StartAutomationExecution calls on one Automation document whose single critical step is {"name": "awaitReady", "action": "aws:waitForAwsResourceProperty", "timeoutSeconds": 10, "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": "{{ Watched }}", "PropertySelector": "$.Parameter.Value", "DesiredValues": ["ready"]}} — the execution whose Watched parameter already holds the value 'ready' ends AutomationExecutionStatus='Success'; the execution whose Watched parameter holds 'pending' ends 'TimedOut' with DescribeAutomationStepExecutions reporting exactly [("awaitReady", "TimedOut")] and ExecutionEndTime - ExecutionStartTime >= the step's stated 10 s.

Actual (emulator): GetAutomationExecution on the satisfied execution reports AutomationExecutionStatus='TimedOut'. AssertionError at check line 131: "the run whose parameter already read 'ready' ended 'TimedOut', expected 'Success'". The run is terminal, so this is not a never-started execution; the status is simply wrong because the DesiredValues comparison never ends the wait. Parameter names, document names and execution ids are per-run; the requirement is that a wait whose selected property already equals a DesiredValue completes the step Success and only an unmet wait reaches TimedOut after timeoutSeconds.

## Steps to Reproduce
1. ssm:PutParameter two String parameters, one with Value='ready' and one with Value='pending'.
2. ssm:CreateDocument (DocumentType='Automation', DocumentFormat='JSON') with content {"schemaVersion": "0.3", "parameters": {"Watched": {"type": "String"}}, "mainSteps": [{"name": "awaitReady", "action": "aws:waitForAwsResourceProperty", "timeoutSeconds": 10, "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": "{{ Watched }}", "PropertySelector": "$.Parameter.Value", "DesiredValues": ["ready"]}}]}.
3. ssm:StartAutomationExecution(DocumentName=<doc>, Parameters={"Watched": [<the 'ready' parameter>]}) and again with the 'pending' parameter.
4. Poll ssm:GetAutomationExecution on both until AutomationExecutionStatus is terminal. The 'ready' run must be 'Success'; the emulator reports 'TimedOut'.
5. ssm:DescribeAutomationStepExecutions on the 'pending' run must show one step awaitReady TimedOut spanning at least 10 s, and ssm:DescribeAutomationExecutions filtered by ExecutionStatus=TimedOut must list only that run.
6. Re-replay check ssm.automation-wait-step-past-its-timeout-ends-the-run-timed-out.
