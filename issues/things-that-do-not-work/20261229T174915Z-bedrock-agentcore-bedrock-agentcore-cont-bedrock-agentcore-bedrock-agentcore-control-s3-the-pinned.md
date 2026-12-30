Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version|_until#47|Timeout|return value
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.s3#AmazonS3
Issue-Commit: 51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea

# bedrock-agentcore__bedrock-agentcore-control__s3: the pinned-endpoint runtime-session scenario never settles — a code-package agent runtime built from an S3 zip never becomes invocable, so StopRuntimeSession's per-session restart on the pinned version is never graded

> _Note: this issue was identified against the code base at commit `51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopRuntimeSession

## Description
Cause 1 of 1: the whole pinned-endpoint runtime-session scenario reaches no verdict — the check is killed at its 60 s budget before any of its assertions runs.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model) — AgentRuntimeStatus is the enum [CREATING, CREATE_FAILED, UPDATING, UPDATE_FAILED, READY, DELETING, DELETE_FAILED], so a runtime created from a codeConfiguration package must leave CREATING and settle on READY (or CREATE_FAILED) in bounded time; while it is still CREATING the data plane answers a retryable conflict. The rest is recorded behavior only: once a runtime version is pinned to an endpoint, InvokeAgentRuntime on a runtimeSessionId served by that endpoint answers from the pinned version's code; StopRuntimeSession ends only that one session, so the next call on the same session id starts a fresh process still running the pinned version's code (the answer names the same package but a restarted per-process request count), while a session on the DEFAULT endpoint keeps its own process across that stop.

Emulator: no part of this is observable. Every wait in the check is budget-aware (it derives its deadline from ctx.time_left()) and its data-plane calls retry RetryableConflictException with a growing pause, yet the replay reports `Check timed out after 60.0s` with no assertion message. The scenario therefore never reaches the point where a runtime is invocable: the code-package runtime does not leave CREATING / the first InvokeAgentRuntime keeps answering RetryableConflictException, so neither the pinned-version answer, nor StopRuntimeSession's per-session scope, nor the DEFAULT-endpoint session's survival is ever exercised.

Why: a client that packages an agent, uploads the zip to S3, creates the runtime and waits for READY never gets a usable runtime — DescribeAgentRuntime never leaves CREATING and InvokeAgentRuntime never stops answering a retryable conflict. Session management on top of it is unusable in turn: an operator cannot stop one misbehaving session without being able to invoke one, and cannot rely on a pinned endpoint continuing to serve its own version after a stop.

Fix: the agent-runtime lifecycle in the bedrock-agentcore-control crate — the state machine that moves a codeConfiguration runtime from CREATING to READY after its S3 code object is read, and the version/endpoint pinning that the bedrock-agentcore data plane resolves — together with the data plane's session store, so InvokeAgentRuntime stops answering RetryableConflictException once the runtime is READY and StopRuntimeSession ends exactly one runtimeSessionId.

Note: 20261226T044405Z-bedrock-agentcore-a-code-package-codeconfiguration-agent-runtime.md describes a code-package runtime never leaving CREATING; the replay did not mark this check as owned by it, so this check's replay key is filed here.

Traces: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version

## Evidence
Expected (AWS): after CreateAgentRuntime with a codeConfiguration pointing at the uploaded S3 zip, DescribeAgentRuntime reports status READY (AgentRuntimeStatus enum); InvokeAgentRuntime against the endpoint pinned to that version answers the label written into that zip; StopRuntimeSession on one runtimeSessionId ends only that session, and the next InvokeAgentRuntime on the same session id answers from the same pinned package with a restarted per-process request count, while a session on the DEFAULT endpoint keeps its process across the stop.

Actual (emulator): nothing is ever observed. Replay verdict: [mismatch] bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version — "Error: Check timed out after 60.0s", with no assertion message, so the runtime never became invocable and every assertion above is ungraded.

## Steps to Reproduce
1. Create a bucket and upload an agent code zip to it.
2. CreateAgentRuntime with a codeConfiguration naming that S3 object and an execution role.
3. Poll DescribeAgentRuntime and observe that status never leaves CREATING for READY.
4. Call InvokeAgentRuntime with a fresh runtimeSessionId on the endpoint pinned to that version and observe it keeps answering RetryableConflictException rather than the package's label.
5. Because step 4 never succeeds, StopRuntimeSession's per-session scope (next call on the same session id restarts on the pinned version, a DEFAULT-endpoint session keeps its process) can never be exercised.
