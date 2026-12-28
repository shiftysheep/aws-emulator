Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected bedrock-agentcore.runtime-command-stream-orders-events-and-reports-exit-status
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected|run#30|AssertionError|assert (ended["taskStatus"], ended.get("exitCode")) == ("failed", 137), (
Issue-Key: bedrock-agentcore.runtime-command-stream-orders-events-and-reports-exit-status|run#16|AssertionError|assert stop == {"exitCode": -1, "status": "TIMED_OUT"}, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 5cad78f432934c0934c94132b058823bbe1c5fe2

# bedrock-agentcore: 2 net-new command/task termination causes — a stopTask'd code-interpreter task ends 'canceled' with no exitCode instead of failed/137, and a timed-out runtime command reports exitCode 143 instead of -1

> _Note: this issue was identified against the code base at commit `5cad78f432934c0934c94132b058823bbe1c5fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeCodeInterpreter

## Description
Two independent net-new root causes in how the AgentCore data plane reports the TERMINATION of work it was asked to stop or that outlived its timeout. Both checks have moved past the already-filed causes in their area (open issue 20261221T142207Z-bedrock-agentcore-code-interpreter-sandbox-libraries-and-request-body-cap.md covers the sandbox's preinstalled libraries and the request-body cap, and open issue 20261225T011729Z-bedrock-agentcore-2-net-new-invokeagentruntimecommand-causes-a.md covers the implicit shell and the session-storage depth errno); neither covers the exit status reported at termination, and the replay report marks neither check as owned.

Cause 1 of 2: a code-interpreter task ended by stopTask is reported as 'canceled' and carries no exit code.
AWS: recorded behavior only — stopTask with the task's OWN id kills the running shell chain with SIGKILL, so the subsequent getTask reports taskStatus 'failed' together with exitCode 137 (128 + SIGKILL). Smithy: TaskStatus is an enum of [submitted, working, completed, canceled, failed] and getTask/stopTask are modelled ToolName values, so both 'failed' and 'canceled' are representable; the recording fixes which one a stop produces, and that a killed task reports exitCode 137. The same check's earlier steps already pass: stopTask and getTask on an id the session never issued are reported as tool errors ('Error executing tool stop_task: Task not found: <taskId>'), an untouched task ends 'completed' with exitCode 0, and the stop really does end the process early (the 300 s sleep finishes within 60 s).
Emulator: getTask for the stopped task answers structuredContent {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''} — the wrong status member value and no exitCode member at all.
Why: a client cannot tell a killed task from one that never ran, and any caller that branches on exitCode (or reads 137/128+signal to learn the task was killed rather than exiting on its own) gets no value to read; code written against AWS that asserts 'failed'/137 breaks here even though the task really was terminated.
Fix: the task bookkeeping of the code-interpreter tool handler behind InvokeCodeInterpreter — the stopTask path's terminal-state assignment and the getTask projection of exitCode.
Traces: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected.

Cause 2 of 2: a runtime command that outlives its timeout stops with the signal-derived exit code instead of -1.
AWS: recorded behavior only — when a command exceeds the timeout given in InvokeAgentRuntimeCommandRequestBody.timeout, the stream closes with contentStop {"exitCode": -1, "status": "TIMED_OUT"} and the command's late output never arrives. Smithy: ContentStopEvent.exitCode (Integer, required) and ContentStopEvent.status (CommandExecutionStatus, required, enum [COMPLETED, TIMED_OUT]); the status member is already right, so only the exit code diverges. The same check's earlier steps pass, so the stream framing and real exit codes (a shell script's own exit code with status COMPLETED) are correct.
Emulator: contentStop carries {'exitCode': 143, 'status': 'TIMED_OUT'} — the 128+SIGTERM value of whatever the emulator killed, instead of the sentinel -1 AWS reports for a timeout.
Why: -1 is the only value that marks 'no exit code of the program's own', so a client that distinguishes a program that chose to exit 143 from one the service cut short cannot do so; callers keying retries or alarms on exitCode == -1 never fire.
Fix: the timeout path of the InvokeAgentRuntimeCommand handler's command executor — the contentStop serializer must emit exitCode -1 when it emits status TIMED_OUT, rather than the terminated process's wait status.
Traces: bedrock-agentcore.runtime-command-stream-orders-events-and-reports-exit-status.

## Evidence
Cause 1 — AssertionError: "the twin stopped by its own id ended {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''}, expected failed with exit code 137". Everything before it in the same check asserted successfully: the unknown-task-id refusals of both stopTask and getTask (fixed text 'Error executing tool stop_task: Task not found: ' / 'Error executing tool get_task: Task not found: ' with the request's own task id as the variable part), the surviving task's 'completed'/0 and its written file, and the twin reaching 'working' before the stop and settling within 60 s of a 300 s sleep.

Cause 2 — AssertionError: "a command past its 1 s timeout stopped with {'exitCode': 143, 'status': 'TIMED_OUT'}, expected exitCode -1 and status TIMED_OUT". The preceding steps of the same check asserted successfully (a /bin/sh -c script's stdout, stderr and its own exit code with status COMPLETED), so only the timeout's exit code diverges. The 1 s timeout and the 8 s sleep are the request's own values; the requirement is the sentinel exitCode -1 whenever status is TIMED_OUT.

## Steps to Reproduce
Cause 1: StartCodeInterpreterSession on the built-in interpreter aws.codeinterpreter.v1 (sessionTimeoutSeconds 900). InvokeCodeInterpreter name='startCommandExecution' with command "sleep 300 && printf x > twin.txt" and note the issued taskId. Poll InvokeCodeInterpreter name='getTask' until taskStatus is 'working', then call name='stopTask' with that taskId (must not be a tool error). Poll getTask until the task settles. Expect structuredContent taskStatus 'failed' with exitCode 137; observe taskStatus 'canceled' and no exitCode member. (The file the chain would have written must also be absent, which it is.)

Cause 2: put a minimal agent package in S3, create an execution role bedrock-agentcore.amazonaws.com can assume, CreateAgentRuntime with agentRuntimeArtifact.codeConfiguration (PYTHON_3_13, entryPoint ["agent.py"]), networkMode PUBLIC, serverProtocol HTTP, and poll GetAgentRuntime until READY. Then InvokeAgentRuntimeCommand with accept=application/vnd.amazon.eventstream, a runtimeSessionId of 33..256 characters and body={"command": "/bin/sh -c 'sleep 8; echo late'", "timeout": 1}; read every chunk event. Expect the final contentStop to be {"exitCode": -1, "status": "TIMED_OUT"}; observe {"exitCode": 143, "status": "TIMED_OUT"}.
