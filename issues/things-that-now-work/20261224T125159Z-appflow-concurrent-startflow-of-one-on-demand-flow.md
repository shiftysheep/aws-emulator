Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow.concurrent-start-flow-second-call-conflicts
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow.concurrent-start-flow-second-call-conflicts|run#16|AssertionError|assert outcomes.count("ok") == 1, f"expected exactly one racer to start the flow, got {results}"
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: 9b4a66ba893b1c22f66f7c9646376d8cb0637790

# appflow: concurrent StartFlow of one on-demand flow is not refused — both calls start a run instead of one ConflictException

> _Note: this issue was identified against the code base at commit `9b4a66ba893b1c22f66f7c9646376d8cb0637790`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartFlow

## Description
One cause, grounded in one failing behavioural check of the appflow service.

Cause 1 of 1: two near-simultaneous StartFlow calls on the SAME on-demand flow are both accepted, so the flow gets two concurrent runs where AWS admits exactly one and refuses the loser.

AWS: StartFlow "runs the flow immediately" for an on-demand flow and models ConflictException at HTTP 409 (Smithy: StartFlow errors = ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ServiceQuotaExceededException (402); ConflictException doc: "There was a conflict when processing the request"). When two StartFlow calls on one flow are served at the same moment, exactly one records a run and answers with its executionId (StartFlowResponse.executionId, pattern ^\S+$); the other is refused 409 ConflictException with the message 'Conflicts detected while executing request' — that sentence is fixed text in full, it carries no value from the request or from state (recorded behaviour for the message text; the model states the code and status). The admitted run then goes on to finish executionStatus 'Successful'.

Emulator: both racers are accepted. Each answers HTTP 200 with a distinct executionId (the replay shows [('ok', '51df4f29-b1dd-4956-9204-a658ebb84ffb'), ('ok', '7d534cd4-5a72-4ca3-827f-cf7014f6e7a9')]; the two ids are per-run values, only their COUNT is the requirement), and no ConflictException is produced at all. services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/start_flow.rs does contain the intended guard — it refuses with ConflictException + crate::state::CONCURRENT_RUN_CONFLICT when `flow.has_start_in_flight()` — but that predicate does not hold the flow for the duration of a start, so a second call racing the first finds nothing in flight. Hypothesis: the run is performed after the store's guard is released and the run is only marked settled/in-flight around `attach_run_outcome`, so `FlowExecution::is_start_in_flight` reads false for a run whose work has already completed (or never reads true for the window the second caller observes); either way two StartFlow calls on one flow both record runs.

Why: a client that relies on AppFlow serialising on-demand starts (the documented single-run-per-flow conflict) sees two concurrent executions of the same flow against the same source and destination — duplicated output objects, duplicated records at the destination, and two execution records where its bookkeeping expects one. A retry loop that treats ConflictException as 'the run is already going' never gets that signal, so every retry starts another run. Nothing surfaces the conflict, so the divergence is silent and data-plane visible.

Fix: the StartFlow handler's in-flight branch (services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/start_flow.rs) together with the predicate it consults in the flow state (`Flow::has_start_in_flight` / `FlowExecution::is_start_in_flight`, src/state): the flow must be marked as having a start in flight under the same guard that records the run and must stay so until that start's run is attached, so a concurrent StartFlow is refused 409 ConflictException with 'Conflicts detected while executing request'.

Traces: appflow.concurrent-start-flow-second-call-conflicts.

## Evidence
Check appflow.concurrent-start-flow-second-call-conflicts: an on-demand S3-to-S3 CSV flow is created, then two StartFlow calls are issued from a 2-worker ThreadPoolExecutor.

Expected (AWS): exactly one ('ok', <executionId>) and exactly one ('error', ('ConflictException', 'Conflicts detected while executing request')) — HTTP 409 for the refused one — and the admitted execution finishes executionStatus 'Successful'.

Actual (emulator): AssertionError: expected exactly one racer to start the flow, got [('ok', '51df4f29-b1dd-4956-9204-a658ebb84ffb'), ('ok', '7d534cd4-5a72-4ca3-827f-cf7014f6e7a9')] — two HTTP 200 responses, two distinct executionIds, no ConflictException raised. (The two UUIDs are per-run values; the requirement is one success and one 409 ConflictException whose message is the fixed sentence above.)

Code context: src/ops/start_flow.rs returns StartFlowErrorModeled::ConflictException(crate::state::CONCURRENT_RUN_CONFLICT) only when `flow.has_start_in_flight()`, which does not hold across the start that the racing call must collide with.

## Steps to Reproduce
1. Create two S3 buckets granting appflow.amazonaws.com read on the source and write on the destination, and put one small CSV object under the source prefix.
2. CreateFlow an on-demand S3-to-S3 flow (triggerConfig.triggerType=OnDemand, CSV in, JSON out, Filter PROJECTION + Map NO_OP tasks over the columns).
3. Issue two StartFlow(flowName=<flow>) calls concurrently (e.g. ThreadPoolExecutor with 2 workers, no clientToken on either call).
4. Observe both calls answer HTTP 200 with distinct executionId values. AWS admits exactly one and refuses the other with HTTP 409 ConflictException, message 'Conflicts detected while executing request'; DescribeFlowExecutionRecords then shows the single admitted run reaching 'Successful'.
