Issue-Source: trace-sweep-divergence
Issue-Trace: pipeline-start-role-arn-on-own-pipeline-refused
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipeline-start-role-arn-on-own-pipeline-refused
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|StartPipelineExecution|4xx->2xx|$.__type
Issue-Key: sagemaker|StartPipelineExecution|4xx->2xx|$.message
Issue-Key: sagemaker|StartPipelineExecution|4xx->2xx|status
Issue-Key: sagemaker|ListPipelineExecutions|2xx->2xx|$.PipelineExecutionSummaries[*]
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a

# StartPipelineExecution accepts an unsupported RoleArn and records a phantom execution

> _Note: this issue was identified against the code base at commit `e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
3 net-new causes with one root: StartPipelineExecution does not refuse the RoleArn parameter on a pipeline the caller owns, so it starts an execution AWS never starts, and that phantom execution then shows up in the pipeline's execution history. Related open issue 20261216T194000Z-sagemaker-pipelines-accept-requests-aws-refuses-and-under.md covers other pipeline accept/refuse gaps but does NOT carry these replay keys and does not cover this one.

Cause 1 of 3: the RoleArn refusal is missing.
AWS: Smithy: StartPipelineExecution.RoleArn is modeled (target RoleArn, @length 20..2048, @pattern ^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$) but is only honoured for shared/cross-account pipeline execution; for a pipeline in the caller's own account AWS refuses the request. Recorded response: HTTP 400, __type 'ValidationException', message 'RoleArn parameter is not supported for this pipeline execution.' - the entire message is fixed text with no variable part.
Emulator: HTTP 200 - it accepts the request, mints a PipelineExecutionArn and starts the execution.
Why: a client that relies on AWS refusing an unsupported RoleArn (for example to detect that it is configured for the wrong execution mode) gets a success and an execution running under the wrong identity assumption; the misconfiguration is never surfaced.
Fix: StartPipelineExecution's input validation in its handler - refuse 400 ValidationException with that message when RoleArn is supplied for a pipeline owned by the caller's account, before any execution is created.
Traces: pipeline-start-role-arn-on-own-pipeline-refused#task#3.

Cause 2 of 3: the phantom execution is listed while it is running.
AWS: because the start was refused, ListPipelineExecutions for that pipeline returns no summary for it - PipelineExecutionSummaries has no entry at index 0.
Emulator: 200 with an extra PipelineExecutionSummaries[0] carrying the minted PipelineExecutionArn, a StartTime, PipelineExecutionStatus 'Executing' and a generated PipelineExecutionDisplayName.
Why: the history a client reads back contains an execution that AWS would never have created, so counts, status rollups and 'is anything running?' checks are wrong.
Fix: follows from cause 1 - nothing is written to pipeline-execution state once the start is refused; the ListPipelineExecutions projection itself is correct.
Traces: pipeline-start-role-arn-on-own-pipeline-refused#task#4.

Cause 3 of 3: the phantom execution persists into the terminal listing.
AWS: the same listing later in the fixture still has no entry for the refused execution at index 1.
Emulator: 200 with an extra PipelineExecutionSummaries[1] for the same execution, now with PipelineExecutionStatus 'Succeeded'.
Why: as cause 2, and the execution is now recorded as a successful run of the pipeline.
Fix: as cause 2.
Traces: pipeline-start-role-arn-on-own-pipeline-refused#task#7.

## Evidence
Cause 1 pipeline-start-role-arn-on-own-pipeline-refused#task#3 (StartPipelineExecution): status expected 400, got 200; $.__type missing (expected 'ValidationException'); $.message missing (expected 'RoleArn parameter is not supported for this pipeline execution.').
Cause 2 ...#task#4 (ListPipelineExecutions, 200 -> 200): $.PipelineExecutionSummaries[0] extra - expected no entry, got {'PipelineExecutionArn': 'arn:aws:sagemaker:us-west-2:000000000000:pipeline/<pipeline>/execution/<id>', 'StartTime': <ts>, 'PipelineExecutionStatus': 'Executing', 'PipelineExecutionDisplayName': 'execution-<ts>'}.
Cause 3 ...#task#7 (ListPipelineExecutions, 200 -> 200): $.PipelineExecutionSummaries[1] extra - same execution with 'PipelineExecutionStatus': 'Succeeded'.
(The ARN, execution id, display name and timestamps above are per-run values; the requirement is that no summary exists at all.)

## Steps to Reproduce
1. Replay fixture pipeline-start-role-arn-on-own-pipeline-refused. Step task#3 calls StartPipelineExecution on a pipeline in the caller's own account with RoleArn set; AWS answers 400 ValidationException 'RoleArn parameter is not supported for this pipeline execution.' and the emulator answers 200 with a PipelineExecutionArn.
2. Step task#4 then calls ListPipelineExecutions for that pipeline: AWS returns no summary for the refused execution; the emulator lists it with status 'Executing'.
3. Step task#7 repeats the listing: the emulator still lists it, now with status 'Succeeded'.
