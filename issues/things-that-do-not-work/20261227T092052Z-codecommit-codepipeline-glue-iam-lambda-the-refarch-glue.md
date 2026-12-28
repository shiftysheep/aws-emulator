Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__codepipeline__glue__iam__lambda.e2e-diagnose-glue-pipeline-not-running-lifecycle codecommit__codepipeline__glue__iam__lambda.refarch-glue-deploy-reports-success-before-the-glue-run-finishes
Issue-Key: codecommit__codepipeline__glue__iam__lambda.e2e-diagnose-glue-pipeline-not-running-lifecycle|phase#5|AssertionError|raise AssertionError(f'[phase {index}/{len(self.phases)} {name}] {exc}') from exc
Issue-Key: codecommit__codepipeline__glue__iam__lambda.refarch-glue-deploy-reports-success-before-the-glue-run-finishes|_poll#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# codecommit__codepipeline__glue__iam__lambda: the refarch Glue pipeline estate cannot be stood up — the stack's ArtifactBucket is refused 400 AuthorizationHeaderMalformed, and the second pipeline check never reaches a verdict (2 causes)

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
TWO net-new root causes under this service heading.

Cause 1 of 2 — the reference-architecture stack rolls back because its AWS::S3::Bucket artifact bucket is answered CREATE_FAILED. Failing check: codecommit__codepipeline__glue__iam__lambda.e2e-diagnose-glue-pipeline-not-running-lifecycle.
AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; it succeeds and the resource reaches CREATE_COMPLETE, so the CodePipeline artifact store exists and the pipeline can be created. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, both regions being request/endpoint values.
Emulator: `ArtifactBucket` is CREATE_FAILED with the resource handler wrapping HTTP 400 AuthorizationHeaderMalformed ("the region 'us-west-2' is wrong; expecting 'us-east-1'"), the stack goes to ROLLBACK_IN_PROGRESS/ROLLBACK_COMPLETE, and the rollback's own DeleteBucket is refused by the same mismatch so the bucket is left behind. Direct S3 calls from the check's own session succeed in this run, so the CloudFormation resource provider and the S3 authorization check disagree about which region this endpoint serves.
Why: no CodePipeline estate can be deployed at all — every pipeline needs an artifact store bucket — so the whole 4-phase diagnose-lifecycle stops in phase 1 and an operator is told the deployment request was mis-signed rather than what is wrong with the template.
Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — sign and address S3 in the stack's own region instead of demanding us-east-1.
Traces: codecommit__codepipeline__glue__iam__lambda.e2e-diagnose-glue-pipeline-not-running-lifecycle.

Cause 2 of 2 — the pipeline-reports-success-before-the-Glue-run-finishes check makes no progress to any verdict and is killed at the suite's 60 s budget. Failing check: codecommit__codepipeline__glue__iam__lambda.refarch-glue-deploy-reports-success-before-the-glue-run-finishes.
AWS: recorded behavior only — the check creates a CodeCommit repo, an artifact bucket, a Glue job, a launcher Lambda (polled to State Active within 180 s) and a pipeline, seeds `main`, then calls StartPipelineExecution and polls ListActionExecutions until the Deploy action is Succeeded/Failed (its own budget is 900 s). On AWS each of those steps answers promptly and the Deploy action reaches a terminal status.
Emulator: the check reaches no assertion at all within 60 s — no phase message, no refusal, no mismatch; the replay reports only `Check timed out after 60.0s`. Hypothesis: the stall is in the same estate setup as cause 1 (artifact bucket / launcher activation / pipeline execution) rather than in a single operation, but the recording does not name the operation, so this cause is grounded in the stall itself.
Why: a client building this reference architecture gets no answer rather than a wrong one — the claim under test (that a green Deploy stage does not mean the Glue run succeeded) is unobservable, and any caller polling this estate hangs.
Fix: the CodePipeline execution path together with the estate setup it depends on (artifact bucket provisioning, Lambda activation, pipeline action execution) must settle each step so the pipeline's Deploy action reaches a terminal status.
Traces: codecommit__codepipeline__glue__iam__lambda.refarch-glue-deploy-reports-success-before-the-glue-run-finishes.

## Evidence
Cause 1 — expected (AWS): the stack's ArtifactBucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE.
Actual (emulator):
  AssertionError: [phase 1/4 deploy] stack sim2real-refarch-glue-stack-<id> reached 'ROLLBACK_IN_PROGRESS', not CREATE_COMPLETE — read its stack events for the resource that failed: [('ArtifactBucket', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)')]
In that message the fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, request ids, request token and stack name are per-run values.
Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

Cause 2 — expected (AWS): the launcher settles Active, StartPipelineExecution runs, and ListActionExecutions reports the Deploy action Succeeded (the check's own deadlines are 180 s and 900 s).
Actual (emulator):
  Error: Check timed out after 60.0s
No assertion in the check body was reached, so no status, code or message was produced to compare.

## Steps to Reproduce
Cause 1:
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with the refarch template (AWS::S3::Bucket ArtifactBucket + IAM roles + AWS::Glue::Job + AWS::Lambda::Function + AWS::CodePipeline::Pipeline).
3. Poll DescribeStacks: the stack goes to ROLLBACK_IN_PROGRESS/ROLLBACK_COMPLETE; DescribeStackEvents shows ArtifactBucket CREATE_FAILED wrapping an S3 400 AuthorizationHeaderMalformed region mismatch, and the rollback's DeleteBucket refused the same way.
4. Call S3 CreateBucket directly with the same session/region: it succeeds.

Cause 2:
5. Replay codecommit__codepipeline__glue__iam__lambda.refarch-glue-deploy-reports-success-before-the-glue-run-finishes and watch where it stops: create_repository, the artifact bucket, create the Glue job and launcher Lambda, poll GetFunctionConfiguration to Active, create the pipeline, put_file on main, StartPipelineExecution, then poll ListActionExecutions for the Deploy action. No step reaches a terminal status inside the suite's 60 s budget.
