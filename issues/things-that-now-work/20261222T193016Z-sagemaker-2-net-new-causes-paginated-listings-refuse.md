Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.list-pipeline-executions-unissued-next-token-rejected sagemaker.list-pipeline-parameters-unissued-next-token-rejected sagemaker.pipeline-integer-parameter-non-integer-value-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.list-pipeline-executions-unissued-next-token-rejected|run#17|AssertionError|assert (code, message) == ("ValidationException", "Invalid or expired next token"), (
Issue-Key: sagemaker.list-pipeline-parameters-unissued-next-token-rejected|run#20|AssertionError|assert refused == ("ValidationException", "Invalid or expired next token"), (
Issue-Key: sagemaker.pipeline-integer-parameter-non-integer-value-rejected|_wait_finished#27|AssertionError|raise AssertionError(f"execution still {status!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: cb0878b2296cd32b2796340020ec88af9a354fe0

# sagemaker: 2 net-new causes — paginated listings refuse an unissued NextToken with an emulator sentence carrying an unsubstituted "{0}" placeholder, and a Condition-only pipeline execution never leaves Executing

> _Note: this issue was identified against the code base at commit `cb0878b2296cd32b2796340020ec88af9a354fe0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
Two independent root causes in the SageMaker pipeline surface. Each is its own work item; this issue bundles TWO causes and BOTH must be closed before submitting. Neither is covered by an open issue: the pagination wording is net-new for this service (no open sagemaker pagination-token issue exists), and the execution-status cause is adjacent to but distinct from 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md, whose Cause 2 describes an execution that ends 'Failed' with a "no step of it ran" reason — here the execution never reaches ANY terminal status at all.

Cause 1 of 2: a NextToken the service never issued is refused with the emulator's own sentence, and the sentence still contains its unsubstituted format placeholder.
AWS: Smithy: ListPipelineExecutions.NextToken (NextToken, @length 0..8192, pattern .*) and ListPipelineParametersForExecution.NextToken likewise; neither operation models ValidationException (the model declares only ResourceNotFound, HTTP 400), so this is recorded behavior only: AWS refuses a well-formed but never-issued page token with HTTP 400, error code ValidationException and the message "Invalid or expired next token" — fixed text in full, with NO variable part (no token, member name or resource id is interpolated).
Emulator: both listings answer ValidationException with the message 'Invalid pagination token because "{0}".' — not AWS's wording, and the "{0}" is a literal, never-substituted format placeholder left in the served message, so the body is not even a well-formed sentence about the request. Both handlers refuse through one shared constant, crate::state::STALE_PAGE_TOKEN, so the whole service's paginated surface is affected, not just these two operations.
Why: a client that branches on the refusal text (retry a stale cursor vs. surface a bug) matches nothing, and a client or human reading the message is shown an emulator template placeholder instead of a statement about its token; any other paginated SageMaker listing that resolves a token through the same constant diverges identically.
Fix: the shared pagination-token refusal in this crate's state module (the STALE_PAGE_TOKEN wording used by the two listings' NextToken resolution) must produce AWS's ValidationException text for an unresolvable page token, with no format placeholder surviving into the served message.
Traces: sagemaker.list-pipeline-executions-unissued-next-token-rejected, sagemaker.list-pipeline-parameters-unissued-next-token-rejected. Handlers: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_pipeline_executions.rs:301-317, .../list_pipeline_parameters_for_execution.rs:178-192, and the constant in .../src/state.rs.

Cause 2 of 2: a started pipeline execution whose only step is a Condition over literal values never reaches a terminal PipelineExecutionStatus — it is reported 'Executing' indefinitely.
AWS: Smithy: StartPipelineExecution returns PipelineExecutionArn; DescribePipelineExecution returns PipelineExecutionStatus (enum Executing|Stopping|Stopped|Failed|Succeeded|CompletedWithFailures). Recorded behavior: a pipeline whose definition declares one Condition step over literal values (Conditions [{Type: Equals, LeftValue: 4, RightValue: 5}], empty IfSteps/ElseSteps) runs no job work and settles promptly to 'Succeeded'; the recording reaches that terminal status inside the check's own budget.
Emulator: DescribePipelineExecution still reports 'Executing' for such an execution when the check polls it, so the run is observed never settling ("execution still 'Executing'"). The listing path does carry a clock-driven settle (PipelineExecution::settle_status in state.rs, called from ListPipelineExecutions), so the transition exists but is not reached in the time AWS takes.
Why: every client that polls DescribePipelineExecution for a terminal status — including the emulator's own delete path, which waits for executions to end before DeletePipeline — hangs instead of completing; a well-formed, work-free pipeline is indistinguishable from one that is stuck.
Fix: the pipeline-execution status machine in SageMaker state — the settle/transition that StartPipelineExecution schedules and DescribePipelineExecution materialises — must drive an execution with no runnable step work to its terminal status on the same timescale AWS does, and DescribePipelineExecution must materialise the due transition the same way the listing path does.
Traces: sagemaker.pipeline-integer-parameter-non-integer-value-rejected (its earlier assertions — the non-integer default refusal, the non-integer override refusal, and the parameter listing — all passed; only the terminal-status wait failed). Handlers: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/start_pipeline_execution.rs, .../describe_pipeline_execution.rs, and the execution record in .../src/state.rs.

## Evidence
Cause 1:
- sagemaker.list-pipeline-executions-unissued-next-token-rejected: `assert (code, message) == ("ValidationException", "Invalid or expired next token")` failed with "AssertionError: a NextToken the service never issued gave ('ValidationException', 'Invalid pagination token because \"{0}\".')" — the forged token was the well-formed string "c2ltMnJlYWwtZm9yZ2VkLXRva2Vu".
- sagemaker.list-pipeline-parameters-unissued-next-token-rejected: `assert refused == ("ValidationException", "Invalid or expired next token")` failed with "AssertionError: a NextToken the operation never issued must be refused; got ('ValidationException', 'Invalid pagination token because \"{0}\".')" — forged token "c2ltMnJlYWwtcGFyYW1zLW5ldmVyLWlzc3VlZA==".
Expected (both): HTTP 400, Code=ValidationException, Message="Invalid or expired next token" (entirely fixed text). Actual (both): Code=ValidationException, Message='Invalid pagination token because "{0}".' — wrong wording plus a literal unsubstituted "{0}".

Cause 2:
- sagemaker.pipeline-integer-parameter-non-integer-value-rejected: after StartPipelineExecution(PipelineName=<pipeline>, PipelineParameters=[{Name: ShardCount, Value: "7"}]) succeeded and ListPipelineParametersForExecution echoed {ShardCount: "7"}, the wait for a terminal status raised "AssertionError: execution still 'Executing' after -0s" at `_wait_finished(...)`, i.e. DescribePipelineExecution reported PipelineExecutionStatus='Executing' and the check's remaining budget was already consumed. Expected: PipelineExecutionStatus='Succeeded' for a pipeline whose only step is a Condition over literals.

## Steps to Reproduce
Cause 1:
1. CreatePipeline with any definition, StartPipelineExecution once so the pipeline has a run.
2. Call ListPipelineExecutions(PipelineName=<name>, NextToken="c2ltMnJlYWwtZm9yZ2VkLXRva2Vu") — a well-formed token the service never issued. Expect HTTP 400 ValidationException "Invalid or expired next token"; observe ValidationException 'Invalid pagination token because "{0}".'.
3. Call ListPipelineParametersForExecution(PipelineExecutionArn=<arn from step 1>, NextToken="c2ltMnJlYWwtcGFyYW1zLW5ldmVyLWlzc3VlZA==") — same expectation, same divergent body.

Cause 2:
1. CreateRole trusting sagemaker.amazonaws.com with no permissions.
2. CreatePipeline(PipelineName=<name>, RoleArn=<role>, PipelineDefinition={"Version":"2020-12-01","Parameters":[{"Name":"ShardCount","Type":"Integer","DefaultValue":3}],"Steps":[{"Name":"LiteralGate","Type":"Condition","Arguments":{"Conditions":[{"Type":"Equals","LeftValue":4,"RightValue":5}],"IfSteps":[],"ElseSteps":[]}}]}).
3. StartPipelineExecution(PipelineName=<name>, PipelineParameters=[{"Name":"ShardCount","Value":"7"}]).
4. Poll DescribePipelineExecution(PipelineExecutionArn=<arn>) for a status in (Succeeded, Failed, Stopped). Expect 'Succeeded' within seconds; observe 'Executing' persisting.
