Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected
Issue-Key: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected|_finished#24|AssertionError|raise AssertionError(f"no finished execution of {pipeline} within {budget_s:.0f} s: "
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# codepipeline__lambda: a pipeline with an S3 source and two Lambda-invoke actions never leaves InProgress, so no Lambda job result is ever graded

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
Cause 1 of 1: a CreatePipeline-started execution of a two-stage pipeline (S3 source -> two AWS/Lambda Invoke actions) is still reported InProgress and never reaches a terminal status, so none of the Lambda job-result behaviour behind it is exercised. Failing check: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected.

AWS: recorded behavior only for the timing; the modelled surface is CodePipeline ListPipelineExecutions / GetPipelineState / ListActionExecutions plus the Lambda job APIs PutJobSuccessResult and PutJobFailureResult. On AWS, CreatePipeline starts an execution immediately; the S3 source action fetches the object, each AWS/Lambda Invoke action is handed to the named function as a CodePipeline.job event (job id a UUID, data.actionConfiguration.configuration.UserParameters as declared, data.inputArtifacts[0].location.s3Location.bucketName the artifact store), and the execution reaches a terminal status — Failed here, because the second action's function calls PutJobFailureResult with failureDetails{type:JobFailed}. GetPipelineState then reports that action Failed with errorDetails.code "JobFailed" and errorDetails.message the function's message, ListActionExecutions reports the first action Succeeded with its reported outputVariables, and a later PutJobSuccessResult for that already-terminated job is refused with InvalidJobStateException whose message is the fixed text "Job with id " + <the job id from the request> + " has already terminated" (only the id is a value from the request).

Emulator: ListPipelineExecutions(pipelineName=<pipeline>) reported pipelineExecutionSummaries[0].status == 'InProgress' and never anything else, so the execution did not terminate. The check never got past that poll: every later assertion (job-event field fidelity, Failed action state with JobFailed errorDetails, Succeeded action with outputVariables, the InvalidJobStateException refusal of PutJobSuccessResult on a terminated job) was therefore never graded. The same replay also shows the emulator consuming essentially the whole per-check budget in the set-up calls before that poll: when CreatePipeline returned, only ~58 s of the 900 s budget was left, which is why the poll's own budget computed to -32 s and it could take a single observation.

Why: a client driving a Lambda-invoke pipeline gets an execution that never finishes — polling ListPipelineExecutions or waiting on GetPipelineState hangs forever rather than reporting Succeeded/Failed, and no job is ever delivered to the function, so PutJobSuccessResult/PutJobFailureResult are never called and the action never records a result. Any orchestration gated on a terminal pipeline status deadlocks.

Fix: belongs in the CodePipeline execution engine — the stage/action dispatcher that must advance an InProgress execution through its stages, dispatch an AWS/Lambda Invoke action as a job to the named function, and settle the execution on the job result — together with whatever in the set-up path (CreateFunction / CreatePipeline) makes those calls take minutes. Related open issues describe neighbouring causes but do not cover this check: 20261227T184206Z-codepipeline-s3-source-action-fails-on-the-emulator.md (S3 source read refused, executions end Failed), 20261227T100005Z-codepipeline-lambda-s3-a-lambda-invoke-action-never.md (Lambda-invoke action produces no output artifact, execution Failed at Source) and 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md (executions never reach a terminal state) — here the execution is stuck InProgress rather than Failed, and the Lambda job-result surface is the part left unreached.

Traces: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected (mismatch).

## Evidence
Check codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected, verdict mismatch.
Expected (AWS): ListPipelineExecutions reports the first execution with a terminal status (Failed for this declaration) within the poll budget; GetPipelineState's "Trip" action reads status Failed with errorDetails.code "JobFailed" and the function's JSON message; ListActionExecutions reports "Echo" Succeeded with outputVariables {echo:<UserParameters>, bucket:<artifact bucket>}; PutJobSuccessResult(jobId=<that job id>) is refused InvalidJobStateException "Job with id <job id> has already terminated".
Actual (emulator): the execution stayed InProgress. AssertionError: no finished execution of <pipeline> within -32 s: ['InProgress'] — i.e. the only observation of pipelineExecutionSummaries showed status 'InProgress', and the poll had no budget left because the preceding S3/IAM/Lambda/CreatePipeline set-up consumed ~840 s of the check's 900 s. No job was delivered to the function, so none of the job-result assertions were reached. (Pipeline name, bucket name, nonce and the remaining-seconds figure are per-run values.)

## Steps to Reproduce
1. Create a versioned S3 bucket and put a zip at feed/input.zip; create a CodePipeline service role (s3 read/write on that bucket, lambda:InvokeFunction) and a Lambda execution role allowed codepipeline:PutJobSuccessResult/PutJobFailureResult.
2. CreateFunction a python3.12 function whose handler reads event["CodePipeline.job"] and calls PutJobFailureResult (failureDetails type JobFailed) when UserParameters starts with "fail:", otherwise PutJobSuccessResult with outputVariables {echo, bucket}.
3. CreatePipeline with stage "Ingest" (AWS/S3 Source, PollForSourceChanges false, output artifact Feed) and stage "Work" with two AWS/Lambda Invoke actions on that function, UserParameters "pass-<nonce>" and "fail:halted-<nonce>", both taking Feed as input artifact.
4. Poll ListPipelineExecutions(pipelineName=<pipeline>).
   Expected: the execution leaves InProgress and ends Failed; observed: status stays 'InProgress'.
5. (Unreached) GetPipelineState / ListActionExecutions for the per-action statuses and outputVariables, then PutJobSuccessResult on the failed job expecting InvalidJobStateException.
