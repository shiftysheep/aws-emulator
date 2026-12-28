Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda.failed-invoke-job-withholds-the-next-stage-until-it-succeeds codepipeline__lambda.invoke-action-without-job-result-stays-in-progress-until-abandoned codepipeline__lambda.invoke-job-event-configuration-matches-get-job-details codepipeline__lambda.lambda-invoke-action-without-function-name-rejected codepipeline__lambda.variable-reference-to-an-undeclared-namespace-rejected-and-a-lambda-variable-resolves-downstream
Issue-Key: codepipeline__lambda.failed-invoke-job-withholds-the-next-stage-until-it-succeeds|run#41|AssertionError|assert (error.get("code"), error.get("message")) == ("JobFailed", reason), (
Issue-Key: codepipeline__lambda.invoke-action-without-job-result-stays-in-progress-until-abandoned|run#34|AssertionError|assert src != "Failed", f"the S3 source action failed: {view['actions'][('Source', 'Fetch')]!r}"
Issue-Key: codepipeline__lambda.invoke-job-event-configuration-matches-get-job-details|run#38|AssertionError|assert status == "Succeeded", f"the pipeline execution ended {status!r}, expected 'Succeeded'"
Issue-Key: codepipeline__lambda.lambda-invoke-action-without-function-name-rejected|run#46|AssertionError|assert status == "Succeeded", f"the accepted pipeline's execution ended {status!r}"
Issue-Key: codepipeline__lambda.variable-reference-to-an-undeclared-namespace-rejected-and-a-lambda-variable-resolves-downstream|run#32|AssertionError|assert final["status"] == "Succeeded", (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 6c8816ffbb935e75796a2d5388980c12514f78f2

# codepipeline__lambda: 2 causes — the S3 Source action is refused by the emulator's own read (400 AuthorizationHeaderMalformed) so no Lambda-invoke pipeline can run, and a failed invoke action reports empty errorDetails instead of JobFailed

> _Note: this issue was identified against the code base at commit `6c8816ffbb935e75796a2d5388980c12514f78f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
This issue carries TWO net-new root causes under the `codepipeline__lambda` heading, grounded in the 5 failing checks in trace_ids (the sixth, lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected, is OWNED by 20261225T212821Z-codepipeline-lambda-an-s3-source-two-lambda-invoke.md and is excluded). A fixer must close both. That open issue does NOT cover these: it carries only its own replay key.

=== Cause 1 of 2: every S3-source + Lambda-invoke pipeline ends Failed at the Source action (4 checks) ===
AWS: recorded behavior only for the internal read; Smithy (codepipeline-2015-07-09): GetPipelineState reports actionStates[].latestExecution{status, summary @length 1..2048, errorDetails{code,message}}. With a source object that exists, the Source action reaches 'Succeeded' with no errorDetails and the execution continues into the Invoke stage. AWS's S3 answers 400 AuthorizationHeaderMalformed 'The authorization header is malformed; the region \'<signed region>\' is wrong; expecting \'<bucket region>\'' only on a genuine credential-scope/bucket-region mismatch, never for a bucket created and read through the same regional endpoint.
Emulator: the Source action ends 'Failed' with errorDetails.code 'RevisionUnavailable' and summary/message "the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signed region>' is wrong; expecting '<endpoint region>'" — fixed text 'the source object s3://' + '/' + ' could not be read: ' plus the relayed S3 error's fixed text; bucket, key and the two region names are the variable parts — and the execution ends 'Failed' before any Lambda action runs. The harness had already PUT the object through the same endpoint successfully. Hypothesis: the S3 request-authentication path validates the credential-scope region against a hard-wired/default us-east-1 instead of the region the emulator serves.
Why: no Lambda-invoke integration is reachable at all — the function is never invoked, output variables never resolve, and the refusal checks that need a healthy accepted control pipeline (missing FunctionName, undeclared variable namespace) grade nothing.
Fix: the S3 service's SigV4 credential-scope/region validation and/or the region the internal S3 client used by the CodePipeline source-action reader signs for.

=== Cause 2 of 2: a failed Lambda invoke action's errorDetails are empty instead of reporting the job's failure (1 check) ===
AWS: Smithy: ActionExecution.errorDetails is ErrorDetails{code: Code, message: Message}; GetPipelineState/ListActionExecutions report, for an Invoke action settled by PutJobFailureResult(failureDetails{type: JobFailed, message}), errorDetails.code 'JobFailed' and errorDetails.message equal to the failureDetails.message the worker supplied (fixed part: the code 'JobFailed'; variable part: the worker's message), and the action status 'Failed'.
Emulator: the gate action's errorDetails are reported as {} — the code and message the worker put with PutJobFailureResult are dropped, so the action carries no diagnosis at all.
Why: a client cannot tell why the action failed: the reason the job reported is lost, and the downstream stage is withheld with no explanation to surface in the console or in an audit.
Fix: the PutJobFailureResult handler's write of failureDetails onto the action execution record, and the GetPipelineState / ListActionExecutions serializers that must emit errorDetails{code,message} for it.

Traces: the 5 check ids in trace_ids (cause 1: the four execution-Failed checks; cause 2: failed-invoke-job-withholds-the-next-stage-until-it-succeeds).

## Evidence
Cause 1 — codepipeline__lambda.invoke-action-without-job-result-stays-in-progress-until-abandoned: AssertionError: the S3 source action failed: {'status': 'Failed', 'summary': "the source object s3://<bucket>/source/input.zip could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", 'errorDetails': {'code': 'RevisionUnavailable', 'message': "the source object s3://<bucket>/source/input.zip could not be read: AuthorizationHeaderMalformed: ..."}}. codepipeline__lambda.variable-reference-to-an-undeclared-namespace-rejected-and-a-lambda-variable-resolves-downstream: AssertionError: execution ended 'Failed'; actions [('Fetch', 'Failed', {... same message ...})]. codepipeline__lambda.invoke-job-event-configuration-matches-get-job-details: AssertionError: the pipeline execution ended 'Failed', expected 'Succeeded'. codepipeline__lambda.lambda-invoke-action-without-function-name-rejected: AssertionError: the accepted pipeline's execution ended 'Failed'.
Cause 2 — codepipeline__lambda.failed-invoke-job-withholds-the-next-stage-until-it-succeeds: AssertionError: the gate action's errorDetails were {}, expected JobFailed with the job's message. Expected errorDetails = {'code': 'JobFailed', 'message': '<the failureDetails.message the worker supplied>'}.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the 5 check ids in trace_ids.
2. Cause 1: create a bucket, PUT a zip at source/input.zip (200), CreatePipeline with Source {owner: AWS, provider: S3} on that object plus an Invoke stage {owner: AWS, provider: Lambda, configuration: {FunctionName: <fn>}} and StartPipelineExecution; poll GetPipelineState. AWS: Source Succeeded, the Invoke action starts; the emulator: Source Failed with errorDetails.code 'RevisionUnavailable' and the relayed 400 AuthorizationHeaderMalformed message, execution Failed.
3. Cause 2: with a job delivered to the function, call PutJobFailureResult(jobId=<job>, failureDetails={type: 'JobFailed', message: '<reason>'}) and then GetPipelineState / ListActionExecutions for that action. AWS reports status 'Failed' with errorDetails {'code': 'JobFailed', 'message': '<reason>'}; the emulator reports errorDetails {}.
