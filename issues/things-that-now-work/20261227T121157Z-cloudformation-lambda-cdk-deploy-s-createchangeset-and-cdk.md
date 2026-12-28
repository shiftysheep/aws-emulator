Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.cdk-provider-framework-on-event-data-resolves-through-getatt cloudformation__lambda.cdk-provider-framework-on-event-error-fails-the-resource-and-rolls-back cloudformation__lambda.cdk-deploy-lambda-version-alias-invoke-reads-back-configuration cloudformation__lambda.e2e-cfnuf-fix-cloudformation-update-failed-stack-lifecycle
Issue-Key: cloudformation__lambda|DescribeStacks|ValidationError
Issue-Key: cloudformation__lambda.cdk-deploy-lambda-version-alias-invoke-reads-back-configuration|_bootstrap#12|AssertionError|assert result.returncode == 0, (
Issue-Key: cloudformation__lambda.e2e-cfnuf-fix-cloudformation-update-failed-stack-lifecycle|phase#8|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__lambda: `cdk deploy`'s CreateChangeSet and `cdk bootstrap` are refused with 'S3 error: The authorization header is malformed ... expecting us-east-1', and the update-failed lifecycle never deploys (2 causes)

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
2 net-new root causes in this service.

Cause 1 of 2: CreateChangeSet made by `cdk deploy` after the CDK has published its assets is refused by the emulator's own S3 Region gate, so no CDK custom-resource-provider stack is ever created.
AWS: once the CDK has published a template and asset to the staging bucket in the caller's Region, `cdk deploy` calls CreateChangeSet with a TemplateURL in that bucket; S3 authorizes the service's us-west-2-scoped read because the bucket is in us-west-2, the change set is created and the stack settles CREATE_COMPLETE. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: `cdk deploy` reports "creating CloudFormation changeset..." and then "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html", exits 1 and leaves no stack — a later DescribeStacks answers ValidationError "Stack with id <name> does not exist". `cdk bootstrap` fails earlier in the same way on its StagingBucket (AWS::S3::Bucket CREATE_FAILED, HandlerErrorCode InvalidRequest, deploymentErrorCode 'S3Bucket:InvalidRequest').
Why: the CDK provider framework — onEvent data resolution through Fn::GetAtt, onEvent error handling and rollback, and version/alias deploys — is entirely unreachable; no CDK application deploys against the emulator outside us-east-1.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, plus CloudFormation's own S3 client for TemplateURL and the AWS::S3::Bucket resource handler.
Traces: cloudformation__lambda.cdk-provider-framework-on-event-data-resolves-through-getatt, cloudformation__lambda.cdk-provider-framework-on-event-error-fails-the-resource-and-rolls-back, cloudformation__lambda.cdk-deploy-lambda-version-alias-invoke-reads-back-configuration

Cause 2 of 2: the UPDATE_FAILED-recovery lifecycle cannot get past its deploy phase.
AWS: the scenario's phase-1 CreateStack settles CREATE_COMPLETE so the later phases can drive the stack into UPDATE_FAILED and recover it.
Emulator: phase 1 ends ROLLBACK_COMPLETE (recorded behavior only — the replay records the terminal status), so the UPDATE_FAILED recovery path is never exercised. Hypothesis: the stack carries an S3-backed resource and hits the same Region gate as Cause 1.
Why: a client cannot reproduce or diagnose the UPDATE_FAILED recovery flow against the emulator.
Fix: the CreateStack provisioning path for this template's resources (see Cause 1's S3 Region gate).
Traces: cloudformation__lambda.e2e-cfnuf-fix-cloudformation-update-failed-stack-lifecycle

## Evidence
cdk-provider-framework-on-event-data-resolves-through-getatt:
  expected: `cdk deploy` exits 0 and the stack exists
  actual:   AssertionError: `cdk deploy` exited 1 and left no stack 'sim2real-cdkprov-0762a3ff00db' (An error occurred (ValidationError) when calling the DescribeStacks operation: Stack with id sim2real-cdkprov-0762a3ff00db does not exist); output tail: "... creating CloudFormation changeset...\nS3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\n..."

cdk-deploy-lambda-version-alias-invoke-reads-back-configuration:
  expected: `cdk bootstrap` exits 0
  actual:   exits 1; StagingBucket (AWS::S3::Bucket) CREATE_FAILED with the S3 400 'authorization header is malformed ... expecting us-east-1' message (HandlerErrorCode: InvalidRequest)

e2e-cfnuf-fix-cloudformation-update-failed-stack-lifecycle:
  expected: [phase 1/5 deploy] stack reaches CREATE_COMPLETE
  actual:   AssertionError: [phase 1/5 deploy] stack sim2real-cfnuf-e2e-79824d3cfbfc reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE

## Steps to Reproduce
1. Point the CDK/SDK at the emulator with region us-west-2.
2. `cdk bootstrap aws://<account>/us-west-2` — it exits 1 on the StagingBucket.
3. With a bootstrapped-equivalent bucket in place, `cdk deploy` a stack using the CDK provider framework: the CLI publishes the assets, then prints "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" and exits 1, leaving no stack.
