Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__sqs.deploy-cfn-change-set-with-stage-outside-allowedvalues-rejected cloudformation__s3__sqs.deploy-cfn-omitted-queue-properties-keep-service-defaults cloudformation__s3__sqs.deploy-cfn-s3-template-findinmap-drives-deployed-queue cloudformation__s3__sqs.deploy-cfn-s3-template-findinmap-drives-queue-retention-and-visibility cloudformation__s3__sqs.deploy-cfn-s3-template-key-absent-rejected cloudformation__s3__sqs.deploy-cfn-stack-update-remaps-stage-in-place cloudformation__s3__sqs.deploy-cfn-stack-update-to-unmapped-stage-rejected cloudformation__s3__sqs.deploy-cfn-template-body-and-url-together-rejected cloudformation__s3__sqs.deploy-cloudformation-3-include-snippet-snapshotted-until-stack-update cloudformation__s3__sqs.deploy-cloudformation-3-include-transform-injects-queue-properties cloudformation__s3__sqs.deploy-cloudformation-3-include-without-auto-expand-rejected cloudformation__s3__sqs.sam-serverless-application-s3-location-creates-real-nested-stack
Issue-Key: cloudformation__s3__sqs|CreateStack|ValidationError
Issue-Key: cloudformation__s3__sqs.deploy-cfn-s3-template-key-absent-rejected|run#22|AssertionError|assert message == want_message, (
Issue-Key: cloudformation__s3__sqs.deploy-cloudformation-3-include-snippet-snapshotted-until-stack-update|run#13|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__s3__sqs.deploy-cloudformation-3-include-transform-injects-queue-properties|run#14|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__s3__sqs.deploy-cloudformation-3-include-without-auto-expand-rejected|run#23|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__s3__sqs.sam-serverless-application-s3-location-creates-real-nested-stack|_execute_change_set#14|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack_name} ended in {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__s3__sqs: CreateStack with an S3 TemplateURL and the AWS::Include transform are refused by the emulator's own S3 ('expecting us-east-1'), so no mapped-queue stack can be deployed

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 12 failing checks.

Cause 1 of 1: every S3 object CloudFormation fetches for itself — a TemplateURL, an AWS::Include Location, a SAM AWS::Serverless::Application Location — is refused by the emulator's S3 on a Region check.
AWS: S3 authorizes a SigV4 request when the Credential scope Region matches the Region of the addressed bucket, so a template PutObject'd into a us-west-2 bucket is fetched successfully and CreateStack/UpdateStack returns a StackId and the stack settles CREATE_COMPLETE. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text with both Regions taken from the request and the bucket's stored location) is AWS's answer only when the two differ. For a key that is genuinely absent, CreateStack answers ValidationError "S3 object does not exist. Bucket: <bucket>, Key: <key>. Error: NoSuchKey".
Emulator: CreateStack/UpdateStack with TemplateURL answers `ValidationError` "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", and the AWS::Include/Serverless::Application paths fail the same way (sam-serverless-application-s3-location-creates-real-nested-stack ends ROLLBACK_COMPLETE). The absent-key negative gets the same message as the present-key positive, so the two cannot be told apart.
Why: no client can deploy a template from S3, use the AWS::Include transform, or nest a SAM application from S3 outside us-east-1, and a client branching on NoSuchKey sees an unrelated signing error.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, plus CloudFormation's S3 client for TemplateURL, AWS::Include and AWS::Serverless::Application Location fetches.
Traces: cloudformation__s3__sqs.deploy-cfn-change-set-with-stage-outside-allowedvalues-rejected, cloudformation__s3__sqs.deploy-cfn-omitted-queue-properties-keep-service-defaults, cloudformation__s3__sqs.deploy-cfn-s3-template-findinmap-drives-deployed-queue, cloudformation__s3__sqs.deploy-cfn-s3-template-findinmap-drives-queue-retention-and-visibility, cloudformation__s3__sqs.deploy-cfn-s3-template-key-absent-rejected, cloudformation__s3__sqs.deploy-cfn-stack-update-remaps-stage-in-place, cloudformation__s3__sqs.deploy-cfn-stack-update-to-unmapped-stage-rejected, cloudformation__s3__sqs.deploy-cfn-template-body-and-url-together-rejected, cloudformation__s3__sqs.deploy-cloudformation-3-include-snippet-snapshotted-until-stack-update, cloudformation__s3__sqs.deploy-cloudformation-3-include-transform-injects-queue-properties, cloudformation__s3__sqs.deploy-cloudformation-3-include-without-auto-expand-rejected, cloudformation__s3__sqs.sam-serverless-application-s3-location-creates-real-nested-stack

The open issue 20261113T183248Z-cloudformation-s3-sqs-an-aws-include-transform-failure.md covers the AWS::Include failure wording for two other checks in this service; it does not carry these twelve replay keys.

## Evidence
deploy-cfn-s3-template-findinmap-drives-deployed-queue (and 6 sibling TemplateURL checks):
  expected: CreateStack returns a StackId and the stack settles CREATE_COMPLETE
  actual:   botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'

sam-serverless-application-s3-location-creates-real-nested-stack:
  expected: stack CREATE_COMPLETE with a real nested child stack
  actual:   AssertionError: stack sim2real-sam-app-766195c19b30 ended in 'ROLLBACK_COMPLETE'

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateBucket (no LocationConstraint); PutObject a template declaring an AWS::SQS::Queue with Mappings/Fn::FindInMap.
3. CreateStack(TemplateURL='https://s3.us-west-2.amazonaws.com/<bucket>/<key>'): it answers ValidationError "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" instead of returning a StackId.
4. Repeat with a key that does not exist: the same message is returned instead of 'S3 object does not exist. Bucket: <bucket>, Key: <key>. Error: NoSuchKey'.
