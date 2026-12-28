Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected
Issue-Key: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected|_finished#24|AssertionError|raise AssertionError(f"no finished execution of {pipeline} within {budget_s:.0f} s: "
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 82516bc330aaf2b006a50bb9dfad70190c4036e3

# codepipeline__lambda: an S3-source + two-Lambda-invoke pipeline execution still never leaves InProgress, so the job failure, its errorDetails and the terminated-job refusal stay unreachable

> _Note: this issue was identified against the code base at commit `82516bc330aaf2b006a50bb9dfad70190c4036e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
REOPENS 20261225T212821Z-codepipeline-lambda-an-s3-source-two-lambda-invoke.md: that issue carried this exact check's replay key (Issue-Trace-Ids: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected) and is now listed as fixed, but the check fails again with the same symptom and the same assertion site (_finished / ListPipelineExecutions still reading 'InProgress'). This is not a new defect — it is that defect persisting after the fix.

Cause 1 of 1: an execution of a pipeline whose second stage holds two Invoke/AWS/Lambda actions never reaches a terminal PipelineExecutionStatus.
Failing check: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected.

AWS: Smithy (codepipeline-2015-07-09): ListPipelineExecutions -> pipelineExecutionSummaries[].status : PipelineExecutionStatus (Cancelled, InProgress, Stopped, Stopping, Succeeded, Superseded, Failed); GetPipelineState -> stageStates[].actionStates[].latestExecution{status, errorDetails{code,message}}; PutJobSuccessResult{jobId @pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$, outputVariables} errors InvalidJobStateException | JobNotFoundException | OutputVariablesSizeExceededException | ValidationException, all HTTP 400. CreatePipeline itself starts an execution. That execution runs the Source/AWS/S3 action, dispatches each Invoke/AWS/Lambda action's job to the configured function, and the function settles its job with PutJobSuccessResult{jobId, outputVariables} or PutJobFailureResult{jobId, failureDetails{type:'JobFailed', message}}; the execution then leaves InProgress. With one succeeding and one failing job in the same stage the execution settles 'Failed', the failing action's actionState reads status 'Failed' with errorDetails{code:'JobFailed', message: the worker's message verbatim}, ListActionExecutions' succeeding action carries its reported outputVariables, and a later PutJobSuccessResult on the already-terminated job is refused HTTP 400 InvalidJobStateException with message "Job with id <job id> has already terminated" — fixed text "Job with id " + " has already terminated", the variable part being the job's own UUID taken from the request. No particular duration is a requirement; only the terminal status is.

Emulator: recorded behavior only — ListPipelineExecutions reports a single summary still 'InProgress' when the check gives up: ['InProgress']. No Lambda job is dispatched or settled, so none of the downstream behavior the check grades (the failure note reaching errorDetails, the UUID job id, the successful action's outputVariables, the InvalidJobStateException refusal of a success on the terminated job) is ever reachable.

Note for the fixer: related OPEN issue 20261227T100005Z-codepipeline-lambda-2-causes-the-s3-source-action.md does NOT carry this check — it explicitly excludes it (it was OWNED at filing time by the now-fixed issue above), and its replay-key set lists only the other five codepipeline__lambda checks. Its Cause 1 records a different terminal symptom for the same stage shape (the Source action ending 'Failed' with the emulator's own 400 AuthorizationHeaderMalformed on its source-object read), whereas this check observes the execution hanging in InProgress instead; the two may share a root cause in the execution engine's advance loop but neither issue carries the other's replay key. Also worth checking alongside: the check's poll budget had already been consumed by its own setup when _finished ran (the budget computed to -32 s, i.e. ~840 s of a 900 s wall budget went to S3 + IAM + CreateFunction/function_active waiter), so the InProgress reading above is a single read; the same stuck-execution symptom is recorded with a full budget by the reopened issue.

Why: a client that creates a pipeline with Lambda invoke actions and polls ListPipelineExecutions / GetPipelineExecution for completion waits forever. No job reaches the function, no action settles, and the pipeline has no observable outcome at all — neither success nor failure — so no automation gated on a pipeline outcome can ever proceed.

Fix: the CodePipeline execution engine's action scheduling/advance loop for Invoke/AWS/Lambda actions — dispatching each action's job to the configured function and settling the action and then the execution on the worker's PutJobSuccessResult / PutJobFailureResult — together with the job-state guard that must then refuse a second result on a terminated job with InvalidJobStateException.

Traces: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected.

## Evidence
AssertionError: no finished execution of <pipeline> within -32 s: ['InProgress'] — raised at check_codepipeline__lambda_lambda_job_failure_reaches_the_action_and_cannot_be_reversed_rejected.py line 195 in _finished, which polls ListPipelineExecutions(pipelineName=<pipeline>) until the newest summary's status leaves ('InProgress','Stopping').

Expected: the newest summary reaches status 'Failed' (one of the stage's two Lambda jobs reports PutJobFailureResult); GetPipelineState's 'Trip' actionState then reads status 'Failed' with errorDetails {'code': 'JobFailed', 'message': <the JSON note the worker reported>}; ListActionExecutions' 'Echo' entry reads 'Succeeded' with output.outputVariables {'echo': <the action's UserParameters>, 'bucket': <the artifact-store bucket>}; PutJobSuccessResult(jobId=<the failed job>) is refused HTTP 400 InvalidJobStateException with message "Job with id <job id> has already terminated" (fixed text "Job with id " ... " has already terminated"; the job UUID is the variable part, taken from the request).

Actual: the single execution summary is still 'InProgress'; no Lambda job is ever dispatched or settled, so every later assertion is unreachable.

Pipeline, bucket and function names, the job UUID, timestamps and the residual poll budget are per-run values, not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected.
2. Create a versioned S3 bucket and PutObject a zip at 'feed/input.zip'.
3. Create an IAM role for lambda.amazonaws.com allowing codepipeline:PutJobSuccessResult and codepipeline:PutJobFailureResult, and a python3.12 function whose handler reads event['CodePipeline.job'] and, depending on the action's UserParameters, either calls PutJobSuccessResult(jobId=..., outputVariables={'echo': <UserParameters>, 'bucket': <input artifact bucket>}) or, for a 'fail:<note>' prefix, PutJobFailureResult(jobId=..., failureDetails={'type': 'JobFailed', 'message': json of {note, job, bucket}}).
4. Create an IAM role for codepipeline.amazonaws.com allowing the bucket's s3 reads/writes and lambda:InvokeFunction.
5. CreatePipeline with artifactStore {type 'S3', location <bucket>}; stage 'Ingest' = one Source/AWS/S3 action on that object (PollForSourceChanges 'false') producing artifact 'Feed'; stage 'Work' = two Invoke/AWS/Lambda actions at runOrder 1 ('Echo' with UserParameters 'pass-<nonce>', 'Trip' with UserParameters 'fail:<note>'), both with inputArtifacts [{'name': 'Feed'}].
6. Poll ListPipelineExecutions(pipelineName=<pipeline>): AWS settles the newest summary at 'Failed'; the emulator leaves it 'InProgress' indefinitely, the function is never invoked, and no job is ever settled.
7. Then observe that GetPipelineState's 'Trip' errorDetails, ListActionExecutions' 'Echo' outputVariables and the InvalidJobStateException refusal of PutJobSuccessResult on the terminated job are all unreachable.
