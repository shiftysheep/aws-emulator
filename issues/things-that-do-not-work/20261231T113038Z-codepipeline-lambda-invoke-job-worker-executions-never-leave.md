Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact codepipeline.lambda-continuation-token-reaches-the-reinvoked-function codepipeline.lambda-output-variables-resolve-in-the-downstream-action codepipeline.put-job-success-output-variables-with-continuation-token-rejected
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.lambda-continuation-token-reaches-the-reinvoked-function|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.lambda-output-variables-resolve-in-the-downstream-action|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.put-job-success-output-variables-with-continuation-token-rejected|_settled_execution#30|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 6c9521781232f28079b980c7bde537ec0dc8bc3b

# codepipeline Lambda-invoke job-worker executions never leave InProgress, so GetJobDetails credentials, continuation tokens, output-variable resolution and the PutJobSuccessResult combined-request refusal are never reached (4 causes)

> _Note: this issue was identified against the code base at commit `6c9521781232f28079b980c7bde537ec0dc8bc3b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
Four behavioral checks of the CodePipeline job-worker / variables surface all die at the same place: a pipeline created with CreatePipeline (an AWS/S3 Source action plus one or more AWS/Lambda Invoke actions) starts an execution that is reported 'InProgress' on every read and never reaches a terminal status, so no job is ever handed to the declared function and none of the job-worker behaviour behind it is exercised. The causes below are the four distinct behaviours that the stuck execution leaves unverified; each must be closed before this issue is submitted.

Shared root cause: the stage/action dispatcher never advances an InProgress execution past its source stage for a Lambda-invoke action. In all four replays ListPipelineExecutions reported exactly one summary with status 'InProgress', lastUpdateTime equal to startTime, sourceRevisions already populated with the S3 version id, trigger.triggerType 'CreatePipeline' — i.e. the source revision was resolved and then nothing moved. The replays also show the set-up calls (S3/IAM/Lambda/CreatePipeline) consuming essentially the whole per-check budget before the poll, which is why each poll budget computed negative and only one observation was taken; that set-up slowness is part of the same defect surface and should be looked at with it.

Cause 1 of 4 — GetJobDetails does not deliver a job, its artifact credentials or its input-artifact location. Failing check: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact.
AWS: Smithy: GetJobDetails -> GetJobDetailsOutput.jobDetails (JobDetails: id, data), errors JobNotFoundException/ValidationException; recorded behavior only for the dispatch itself. On AWS a Lambda-invoke action is handed a 'CodePipeline.job' event; the function's GetJobDetails(jobId=<the id from that event>) answers jobDetails.id equal to that same job id, jobDetails.data.artifactCredentials with all three of accessKeyId, secretAccessKey and sessionToken populated, and jobDetails.data.inputArtifacts[0] carrying name = the declared input artifact name and location.s3Location.bucketName = the pipeline's declared artifact store bucket, objectKey = the stored artifact; reading that object with those credentials yields the bytes that were uploaded (same SHA-256).
Emulator: the execution never leaves InProgress, so the function is never invoked, GetJobDetails is never called, and the whole assertion set (detailsJob == eventJob, credentialsIssued, artifactName, artifactBucket, artifactDigest) is ungraded.
Why: a job worker written against AWS cannot read its own job or fetch its input artifact — it is never invoked at all.
Fix: the CodePipeline execution engine's action dispatcher plus the job store that backs GetJobDetails (job creation on dispatch, artifactCredentials minting, inputArtifacts location binding).

Cause 2 of 4 — a continuation token returned by PutJobSuccessResult never re-invokes the action as a new job. Failing check: codepipeline.lambda-continuation-token-reaches-the-reinvoked-function.
AWS: Smithy: PutJobSuccessResult.continuationToken @length 1..2048. When a worker answers its job with continuationToken=<token>, CodePipeline keeps the action in progress and re-invokes it with a NEW job whose data.continuationToken is exactly that token; the new job's id is a different UUID from the first (matching JobId pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$). The execution then ends Succeeded and ListActionExecutions reports that action Succeeded with the output variables the continued invocation published.
Emulator: no job is ever dispatched, so no continuation is ever scheduled; the execution stays InProgress and the continued action records nothing.
Why: the poll-style/long-running action pattern (report a token, get called back) is unusable; workers that rely on continuation hang forever.
Fix: the execution engine's job lifecycle — PutJobSuccessResult with a continuationToken must re-queue the action as a fresh job carrying that token.

Cause 3 of 4 — action output variables are not published and are not resolved into a downstream action's configuration. Failing check: codepipeline.lambda-output-variables-resolve-in-the-downstream-action.
AWS: Smithy: PutJobSuccessResult.outputVariables (OutputVariablesMap); ListActionExecutions -> actionExecutionDetails[].output.outputVariables and .input.resolvedConfiguration. A producing action that reports outputVariables has them published verbatim on its action-execution output; a downstream action declaring a reference of the form #{<namespace>.<variable>} in its UserParameters keeps that literal text in input.configuration.UserParameters while input.resolvedConfiguration.UserParameters carries the reference replaced by the producer's value, and the consuming function is handed the resolved text.
Emulator: the execution never settles, so no outputVariables are ever recorded and no resolvedConfiguration is ever produced; the variable-namespace resolution path is entirely unexercised.
Why: pipelines that pass values between actions silently lose them — the consumer either sees the unresolved '#{...}' literal or nothing at all.
Fix: the action-execution record's output.outputVariables and input.resolvedConfiguration, plus the variable-namespace resolver in the execution engine.

Cause 4 of 4 — PutJobSuccessResult carrying both a continuationToken and outputVariables is not refused with ValidationException. Failing check: codepipeline.put-job-success-output-variables-with-continuation-token-rejected.
AWS: Smithy: PutJobSuccessResult models ValidationException (client, HTTP 400) alongside InvalidJobStateException / JobNotFoundException / OutputVariablesSizeExceededException. A PutJobSuccessResult that sets BOTH continuationToken and outputVariables is refused HTTP 400 with Error.Code 'ValidationException' and the message, whose text is entirely fixed (no values from the request or state), 'A job can not contain both a continuation token and output variables.' The refused request has no effect: no continuation is scheduled and the rejected variables are not published, so the action's final output.outputVariables contains only what the completing call published.
Emulator: the request is never made, because no job is ever dispatched to the worker; whether the emulator refuses the combination, with what status, code and message, is unverified, and the execution stays InProgress.
Why: a worker that mistakenly combines the two gets no diagnostic and an unterminated job, instead of the documented 400 ValidationException.
Fix: PutJobSuccessResult's input validation (mutually exclusive continuationToken / outputVariables) in the job-result handler, gated behind the dispatcher fix above.

Related open issues describe neighbouring causes but cover none of these four checks: 20261229T161604Z-codepipeline-lambda-a-pipeline-with-an-s3-source.md (same stuck-InProgress symptom, but filed under service codepipeline__lambda and keyed to the lambda-job-failure check — it covers the PutJobFailureResult/InvalidJobStateException surface, not GetJobDetails credentials, continuation tokens, variable resolution or the combined-request ValidationException), 20261227T184206Z-codepipeline-s3-source-action-fails-on-the-emulator.md and 20261227T100005Z-codepipeline-lambda-s3-a-lambda-invoke-action-never.md (executions that end Failed, not ones stuck InProgress), and 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md (CodeBuild chain).

Traces: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact, codepipeline.lambda-continuation-token-reaches-the-reinvoked-function, codepipeline.lambda-output-variables-resolve-in-the-downstream-action, codepipeline.put-job-success-output-variables-with-continuation-token-rejected (all verdict 'mismatch').

## Evidence
All four checks, verdict mismatch, fail in their _settled_execution poll with 'no execution of <pipeline> settled in <N>s; last {...'status': 'InProgress'...}'.

Cause 1 — codepipeline.get-job-details-artifact-credentials-read-the-input-artifact:
Expected (AWS): the execution reaches 'Succeeded'; ListActionExecutions reports the inspecting action Succeeded with output.outputVariables detailsJob == eventJob, credentialsIssued 'yes' (all of accessKeyId/secretAccessKey/sessionToken present on jobDetails.data.artifactCredentials), artifactName = the declared input artifact name, artifactBucket = the declared artifact-store bucket, artifactDigest = the SHA-256 of the uploaded source object.
Actual (emulator): AssertionError: no execution of <pipeline> settled; the single observed summary was status 'InProgress' with lastUpdateTime == startTime and sourceRevisions already carrying the S3 version id. The function was never invoked; no assertion past the poll was graded.

Cause 2 — codepipeline.lambda-continuation-token-reaches-the-reinvoked-function:
Expected (AWS): execution 'Succeeded'; exactly one action execution for the continued action, status Succeeded, output.outputVariables exactly {handedToken, continuedJob}; handedToken begins with the declared UserParameters marker + '/' and ends in the FIRST job's id; continuedJob is a different job id; both match the JobId UUID pattern.
Actual (emulator): execution stayed 'InProgress'; no job, no continuation, no action-execution record.

Cause 3 — codepipeline.lambda-output-variables-resolve-in-the-downstream-action:
Expected (AWS): execution 'Succeeded'; the producing action's output.outputVariables == {mirror: <reversed seed>}; the consumer's input.configuration.UserParameters still the literal {"heard": "#{<namespace>.mirror}:after"} while input.resolvedConfiguration.UserParameters is that reference replaced by the producer's value; the consumer's own output.outputVariables echo the resolved text.
Actual (emulator): execution stayed 'InProgress'; no outputVariables and no resolvedConfiguration were ever recorded.

Cause 4 — codepipeline.put-job-success-output-variables-with-continuation-token-rejected:
Expected (AWS): the worker's PutJobSuccessResult(jobId=<its job>, continuationToken=<token>, outputVariables={...}) is refused HTTP 400 Error.Code 'ValidationException', Message exactly 'A job can not contain both a continuation token and output variables.' (wholly fixed text — no request or state values interpolated); the refusal has no effect, so the action's final output.outputVariables is exactly {refusedCode: 'ValidationException', refusedMessage: <that message>} with neither 'handedToken' (no continuation scheduled) nor 'early' (the refused variables not published).
Actual (emulator): execution stayed 'InProgress'; the call was never made, so the emulator's status/code/message for the combined request is unverified.

(Pipeline names, bucket names, nonces, execution ids, S3 version ids and the negative remaining-seconds figures in the messages are per-run values.)

## Steps to Reproduce
1. Create a versioned S3 bucket, upload a zip source object, and create (a) a CodePipeline service role allowed s3 Get/Put on that bucket and lambda:InvokeFunction, and (b) a Lambda execution role allowed codepipeline:GetJobDetails / PutJobSuccessResult / PutJobFailureResult.
2. CreateFunction a python3.12 function whose handler reads event['CodePipeline.job'] and, depending on the check, (1) calls GetJobDetails and reads its input artifact with jobDetails.data.artifactCredentials, (2) answers the first job with continuationToken=<marker>/<job id> and the continued job with outputVariables {handedToken, continuedJob}, (3) publishes outputVariables consumed by a downstream action via #{<namespace>.<var>}, or (4) calls PutJobSuccessResult with BOTH continuationToken and outputVariables.
3. CreatePipeline (pipelineType V2) with an AWS/S3 Source stage on that object (PollForSourceChanges false) and a stage with one or two AWS/Lambda Invoke actions on that function, taking the source artifact as input.
4. Poll ListPipelineExecutions(pipelineName=<pipeline>) for a terminal status.
   Expected: the execution leaves InProgress and ends 'Succeeded'. Observed: every read reports status 'InProgress' with lastUpdateTime == startTime; it never settles.
5. (Unreached) ListActionExecutions for the per-action status, output.outputVariables and input.resolvedConfiguration, and the PutJobSuccessResult combined-request refusal expecting 400 ValidationException 'A job can not contain both a continuation token and output variables.'
