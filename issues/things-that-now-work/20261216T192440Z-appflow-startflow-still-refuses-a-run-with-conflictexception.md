Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow.start-flow-reused-client-token-returns-the-same-run
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow|StartFlow|ConflictException
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appflow StartFlow still refuses a run with ConflictException while a previous run of the same on-demand flow has not settled

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartFlow

## Description
REOPENS 20261103T051359Z-appflow-startflow-conflictexception-message-for-an-already-running.md: its fix left the call refused.

AWS: StartFlow on an on-demand flow 'runs the flow immediately' and returns 200 with the executionId of the run it started (Smithy: StartFlow -> StartFlowResponse.executionId, ExecutionId len 0..256 pattern ^\S+$; errors AccessDenied/Conflict/InternalServer/ResourceNotFound/ServiceQuotaExceeded). In the recorded behaviour of this check three StartFlow calls on one on-demand flow all answer 200: the first with a fresh clientToken starts run A; the second with the SAME clientToken answers with run A again (idempotent replay); the third with a NEW clientToken starts a distinct run B, and both runs then end 'Successful' with recordsProcessed equal to the 4 source rows. AWS does not refuse the third call merely because run A has not finished.
Emulator: a StartFlow in that sequence is refused with ConflictException (HTTP 409) and message 'Conflicts detected while executing request'. services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/start_flow.rs refuses whenever flow.has_running_execution() is true, and src/state.rs keeps a recorded run non-terminal for EXECUTION_SETTLES_AFTER (500 ms, 'CHOSEN, not documented') after StartFlow returns — so a second StartFlow issued inside that window, even under a brand-new clientToken, is answered 409 instead of starting a run. Hypothesis: the refused call is the new-token StartFlow that follows the idempotent replay within the settle window.
Why: a client that starts back-to-back on-demand runs — the normal way an on-demand flow is driven — gets a 409 where AWS returns 200 and an executionId, so the second run never exists, its rows never land, and retry logic that treats ConflictException as 'already running' loops on a flow that is not.
Fix: the conflict gate in the StartFlow handler (src/ops/start_flow.rs) and the run-settling window it reads (EXECUTION_SETTLES_AFTER / has_running_execution in src/state.rs); the ConflictException message text belongs to the same handler.
Traces: appflow.start-flow-reused-client-token-returns-the-same-run.

## Evidence
Check appflow.start-flow-reused-client-token-returns-the-same-run errored with botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the StartFlow operation: Conflicts detected while executing request. Expected: 200 for each StartFlow — the repeat under the same clientToken returning the first call's executionId, the new-token call returning a distinct executionId, and both runs settling 'Successful' with recordsProcessed == 4. Emulator source: start_flow.rs returns ConflictException when flow.has_running_execution(); state.rs EXECUTION_SETTLES_AFTER = 500 ms keeps the prior run non-terminal.

## Steps to Reproduce
1. Create an on-demand S3-to-S3 CSV flow over a small source object.
2. StartFlow with clientToken T -> note executionId A.
3. StartFlow with the same clientToken T -> must answer executionId A.
4. Immediately StartFlow with a fresh clientToken -> AWS answers 200 with a new executionId; the emulator answers 409 ConflictException 'Conflicts detected while executing request'.
