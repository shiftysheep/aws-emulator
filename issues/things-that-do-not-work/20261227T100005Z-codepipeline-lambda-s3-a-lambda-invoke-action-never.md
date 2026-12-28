Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials codepipeline__lambda__s3.lambda-job-failure-fails-the-stage-until-a-retry-after-the-fix-and-a-second-retry-is-rejected
Issue-Key: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials|run#27|AssertionError|assert final["status"] == "Succeeded", (
Issue-Key: codepipeline__lambda__s3.lambda-job-failure-fails-the-stage-until-a-retry-after-the-fix-and-a-second-retry-is-rejected|run#31|AssertionError|assert latest.get("status") == "Failed", f"CheckGate latest execution {latest!r}"
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 6c8816ffbb935e75796a2d5388980c12514f78f2

# codepipeline__lambda__s3: a Lambda-invoke action never produces its derived output artifact — the execution ends Failed at the Source action and the gate action is never recorded

> _Note: this issue was identified against the code base at commit `6c8816ffbb935e75796a2d5388980c12514f78f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
This issue carries ONE net-new root cause under the `codepipeline__lambda__s3` heading, grounded in the 2 failing checks in trace_ids. The replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: a pipeline with an S3 source feeding a Lambda-invoke action never runs its invoke action — the execution ends 'Failed' at the Source action and GetPipelineState reports no latestExecution for the downstream action, because the read the emulator itself performs against its own S3 of the source object is refused with HTTP 400 AuthorizationHeaderMalformed.
AWS: recorded behavior only for the internal read; Smithy (codepipeline-2015-07-09): GetPipelineState reports stageStates[].actionStates[].latestExecution{status: ActionExecutionStatus, summary, errorDetails{code,message}} and ListActionExecutions reports one record per action per run. With an existing source object the Source action reaches 'Succeeded', the Invoke action runs and, when the function calls PutJobSuccessResult, the action reaches 'Succeeded' and the output artifact object it wrote is present in the artifact store. AWS's S3 answers 400 AuthorizationHeaderMalformed 'The authorization header is malformed; the region \'<signed region>\' is wrong; expecting \'<bucket region>\'' only on a real credential-scope/bucket-region mismatch.
Emulator: the execution ends 'Failed' with the Source action reporting errorDetails.code 'RevisionUnavailable' and the relayed message "the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signed region>' is wrong; expecting '<endpoint region>'" (fixed text plus bucket, key and the two region names as variable parts). Consequently the Hash action has NO action-execution records at all ('Hash action records: []') and the CheckGate action's latestExecution is reported as {} rather than an entry with a status. Hypothesis: the S3 request-authentication path validates the credential-scope region against a hard-wired/default us-east-1 instead of the region the emulator serves.
Why: a client can never observe a Lambda-authored output artifact, a stage held by a failing job, or a retry after the fix: the pipeline dies before the first job is dispatched, and the downstream action is absent from GetPipelineState instead of being reported as not-yet-run.
Fix: the S3 service's SigV4 credential-scope/region validation and/or the region the internal S3 client used by the CodePipeline source-action reader signs for; secondarily the GetPipelineState serializer, which should still report the downstream action's state rather than an empty object.
Traces: the 2 check ids in trace_ids; the same refusal appears verbatim under the codepipeline, codepipeline__kms, codepipeline__lambda, codepipeline__ecr and cloudformation__* headings in this replay.

## Evidence
codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials: AssertionError: execution ended 'Failed'; Hash action records: []. Expected the execution to reach 'Succeeded' with one Hash action record and the derived output artifact object written by the job's credentials.
codepipeline__lambda__s3.lambda-job-failure-fails-the-stage-until-a-retry-after-the-fix-and-a-second-retry-is-rejected: AssertionError: CheckGate latest execution {}. Expected a latestExecution entry with a status for the CheckGate action.
Both pipelines' Source action is an S3 source on an object the harness had already PUT successfully; the same 400 AuthorizationHeaderMalformed refusal ('The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'', relayed as errorDetails.code 'RevisionUnavailable') is recorded verbatim for every other S3-source pipeline in this replay.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the 2 check ids in trace_ids.
2. Create a bucket, PUT a source zip (200), deploy a Lambda function that calls PutJobSuccessResult after writing an output artifact with the job's artifactCredentials.
3. CreatePipeline with Source {owner: AWS, provider: S3} on that object and a stage with an Invoke action {owner: AWS, provider: Lambda, configuration: {FunctionName: <fn>}} declaring an output artifact; StartPipelineExecution.
4. Poll GetPipelineState / ListActionExecutions: AWS reports Source Succeeded, one record for the invoke action and the derived artifact present in the store; the emulator reports the execution Failed, no record for the invoke action, and latestExecution {} for the gate action.
