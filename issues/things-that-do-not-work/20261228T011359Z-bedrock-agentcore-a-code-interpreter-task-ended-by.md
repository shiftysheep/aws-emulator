Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.code-interpreter-stop-task-on-finished-task-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.code-interpreter-stop-task-on-finished-task-rejected|run#23|AssertionError|assert got == (False, {"taskStatus": "canceled", "stdout": "", "stderr": ""}), (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: a7785e523147fa04ca72165fa4e7d8dce457a827

# bedrock-agentcore: a code-interpreter task ended by the stopTask tool reports taskStatus 'failed' with exitCode 137 instead of 'canceled' with no exit code

> _Note: this issue was identified against the code base at commit `a7785e523147fa04ca72165fa4e7d8dce457a827`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeCodeInterpreter

## Description
Cause 1 of 1: after the sandbox tool `stopTask` successfully cancels a working command-execution task, the subsequent `getTask` on that task reports it as a failure rather than as a cancellation. Failing check: bedrock-agentcore.code-interpreter-stop-task-on-finished-task-rejected.

AWS: Smithy (com.amazonaws.bedrockagentcore) — InvokeCodeInterpreter POST /code-interpreters/{codeInterpreterIdentifier}/tools/invoke, input member `name` is the ToolName enum whose values include startCommandExecution, getTask and stopTask; the response is the streaming CodeInterpreterStreamOutput payload whose single result event carries `content` (text blocks), `structuredContent` and `isError`. The per-tool result content is recorded behavior only (devguide: code-interpreter-tool). The recording shows: stopTask on a *working* task answers a non-error result whose text is exactly "Successfully canceled a command execution task"; a getTask on that now-stopped task then answers a non-error result whose structuredContent is exactly {"taskStatus": "canceled", "stdout": "", "stderr": ""} — i.e. the cancelled terminal status, no `exitCode` member at all, and empty stdout/stderr. (The subsequent refusals are also recorded: a second stopTask on it answers isError with text "Error executing tool stop_task: Task cannot be canceled (current status: TaskStatus.CANCELED)" — fixed text with the status name as its only variable part — and stopTask on a never-issued id answers "Error executing tool stop_task: Task not found: <taskId>", the taskId taken from the request.)

Emulator: the stop itself is accepted (the same success text), but getTask on the stopped task then answers a result whose text is "Task <taskId> is failed.", whose structuredContent is {"taskStatus": "failed", "stdout": "", "stderr": "", "exitCode": 137} and whose `isError` is true. So a cancellation is represented as a failed task carrying the SIGKILL-derived exit code 137, and the result event is flagged as an error. Only the status/exitCode/isError shape is the requirement here; the taskId in the text is a per-run value.

Why: a client that cancels a long-running sandbox task and then reads it back cannot tell a deliberate cancellation from a crashed task — it sees isError true plus a non-zero exit code, so retry/alerting logic treats an intentional stop as a tool failure, and the documented `canceled` terminal status (which also gates the follow-up "Task cannot be canceled (current status: TaskStatus.CANCELED)" refusal) is never observable.

Fix: the code-interpreter task state behind InvokeCodeInterpreter in the bedrock-agentcore service — stopTask must settle the task in a `canceled` terminal state distinct from `failed`, and getTask's result serializer for a cancelled task must emit taskStatus "canceled" with empty stdout/stderr, omit `exitCode` entirely, and not set isError.

Note: open issue 20261221T142207Z-bedrock-agentcore-code-interpreter-sandbox-libraries-and-request-body-cap.md also concerns the code-interpreter sandbox, but it covers the preinstalled data libraries and the request-body cap, not the cancelled-task representation, and it does not carry this check id.

Traces: bedrock-agentcore.code-interpreter-stop-task-on-finished-task-rejected.

## Evidence
Expected (AWS): after stopTask succeeds on a working task, getTask answers a non-error result with structuredContent exactly {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''} — no exitCode member, isError false.

Actual (emulator): getTask answers {'text': 'Task <taskId> is failed.', 'structured': {'taskStatus': 'failed', 'stdout': '', 'stderr': '', 'exitCode': 137}, 'isError': True}. AssertionError: "the stopped task ended {...'taskStatus': 'failed'...'exitCode': 137...'isError': True}, expected status canceled with no exit code and no output". The taskId inside the text is a per-run value; the status, the presence of exitCode and the isError flag are the divergence.

## Steps to Reproduce
1. StartCodeInterpreterSession on codeInterpreterIdentifier 'aws.codeinterpreter.v1'.
2. InvokeCodeInterpreter name='startCommandExecution' with command 'sleep 120; echo late' and keep the returned taskId.
3. Poll InvokeCodeInterpreter name='getTask' until taskStatus is 'working'.
4. InvokeCodeInterpreter name='stopTask' with that taskId — it answers 'Successfully canceled a command execution task'.
5. InvokeCodeInterpreter name='getTask' with that taskId — the emulator reports taskStatus 'failed' with exitCode 137 and isError true, instead of taskStatus 'canceled' with no exitCode and isError false.
