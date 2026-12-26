Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected
Issue-Key: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected|_finished#24|AssertionError|raise AssertionError(f"no finished execution of {pipeline} within {budget_s:.0f} s: "
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: a01a31933ed0f24a3db36d7de2f0276c720d8416

# codepipeline__lambda: an S3-source + two-Lambda-invoke pipeline's execution never leaves InProgress, so the reported job failure, its errorDetails and the refusal of a success on the terminated job are all unreachable

> _Note: this issue was identified against the code base at commit `a01a31933ed0f24a3db36d7de2f0276c720d8416`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
Cause 1 of 1 — an execution of a pipeline whose second stage holds two Invoke/AWS/Lambda actions never reaches a terminal PipelineExecutionStatus.

Failing check: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected.

Related open issue, which does NOT carry this check: 20261221T192849Z-codepipeline-3-causes-lambda-invoke-executions-never-leave.md describes the same stuck-execution symptom but is filed under the `codepipeline` service heading and its replay-key set lists only `codepipeline.*` checks; this check is listed under the `codepipeline__lambda` heading and is marked neither ALREADY FILED nor OWNED in the replay report, so it is filed here and should be re-replayed even if that issue is closed.

AWS: Smithy (com.amazonaws.codepipeline): ListPipelineExecutions -> PipelineExecutionSummary.status : PipelineExecutionStatus [Cancelled, InProgress, Stopped, Stopping, Succeeded, Superseded, Failed]; CreatePipeline starts an execution itself. That execution runs the Source/AWS/S3 action, then dispatches each Invoke/AWS/Lambda action's job to the configured function, which reports back with PutJobSuccessResult {jobId, outputVariables} or PutJobFailureResult {jobId, failureDetails{type, message}}; the execution then leaves InProgress for Succeeded or Failed. With one succeeding and one failing job in the same stage, the execution must settle 'Failed', GetPipelineState's failing actionState must read status 'Failed' with errorDetails {code: 'JobFailed', message: <the worker's message>}, ListActionExecutions' succeeding action must carry its reported outputVariables, and a later PutJobSuccessResult on the already-terminated job must be refused with InvalidJobStateException whose message is "Job with id <job id> has already terminated" (fixed text "Job with id " + " has already terminated", variable part the job's UUID). Only the terminal status is the gating observable here — no particular duration is a requirement.

Emulator: recorded behavior only — ListPipelineExecutions reports a single summary that is still 'InProgress' when the check gives up: `['InProgress']`. The Lambda jobs are never settled, so none of the downstream behavior the check grades (the failure note reaching the action's errorDetails, the job id being a UUID, the successful action's outputVariables, and the InvalidJobStateException refusal of a success on the terminated job) is ever reachable. Note for the fixer: the check's poll budget had already been consumed by its setup when `_finished` ran (budget computed to -32 s), so the InProgress read above is a single read; the stuck-execution symptom is the same one the related issue above records with a full budget, and the setup's own slowness (S3 + IAM + CreateFunction/function_active waiter consuming ~840 s of a 900 s wall budget) is worth checking alongside it.

Why: a client that creates a pipeline with Lambda invoke actions and polls ListPipelineExecutions / GetPipelineExecution for completion waits forever: no job is dispatched to or settled from the function, no action ever settles, and the pipeline has no observable outcome at all — success or failure.

Fix: the execution engine's action scheduling/advance loop for Invoke/AWS/Lambda actions — dispatching each action's job to the configured function and settling the action and the execution on the worker's PutJobSuccessResult / PutJobFailureResult — plus the job-state guard that must then refuse a second result on a terminated job.

Traces: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected.

## Evidence
AssertionError: no finished execution of <pipeline> within -32 s: ['InProgress'] (raised from _finished, which polls ListPipelineExecutions(pipelineName=<pipeline>) until the newest summary's status leaves ('InProgress','Stopping')).

Expected: the summary reaches status 'Failed' (one of the stage's two Lambda jobs reports PutJobFailureResult); then GetPipelineState's 'Trip' actionState reads status 'Failed' with errorDetails {'code': 'JobFailed', 'message': '<the JSON note the worker reported>'}; ListActionExecutions' 'Echo' entry reads 'Succeeded' with outputVariables {'echo': '<UserParameters>', 'bucket': '<artifact bucket>'}; PutJobSuccessResult(jobId=<the failed job>) is refused with code InvalidJobStateException and message "Job with id <job id> has already terminated".

Actual: the single execution summary is still 'InProgress'; no Lambda job is ever dispatched or settled, so every later assertion is unreachable. Pipeline/bucket/function names, the job UUID and the residual budget are per-run values, not requirements.

## Steps to Reproduce
1. Create a versioned S3 bucket and PutObject a zip at 'feed/input.zip'.
2. Create an IAM role for lambda.amazonaws.com allowing codepipeline:PutJobSuccessResult/PutJobFailureResult, and a python3.12 function whose handler reads event['CodePipeline.job'], and — depending on the action's UserParameters — either calls PutJobSuccessResult(jobId=..., outputVariables={'echo': <UserParameters>, 'bucket': <input artifact bucket>}) or, for a 'fail:<note>' prefix, PutJobFailureResult(jobId=..., failureDetails={'type': 'JobFailed', 'message': json of {note, job, bucket}}).
3. Create an IAM role for codepipeline.amazonaws.com allowing the bucket's s3 reads/writes and lambda:InvokeFunction.
4. CreatePipeline with artifactStore {type 'S3', location <bucket>}, stage 'Ingest' = one Source/AWS/S3 action (PollForSourceChanges 'false') producing artifact 'Feed', and stage 'Work' = two Invoke/AWS/Lambda actions at runOrder 1 ('Echo' with UserParameters 'pass-<nonce>' and 'Trip' with UserParameters 'fail:<note>'), both with inputArtifacts [{'name': 'Feed'}].
5. Poll ListPipelineExecutions(pipelineName=<pipeline>) — the newest summary stays 'InProgress' and never reaches 'Failed'; the function is never invoked and no job is ever settled.
