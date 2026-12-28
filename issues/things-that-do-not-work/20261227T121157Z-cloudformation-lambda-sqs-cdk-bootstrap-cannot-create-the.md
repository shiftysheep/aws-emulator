Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__sqs.cdk-deploy-lambda-sqs-event-source-processes-and-drains
Issue-Key: cloudformation__lambda__sqs.cdk-deploy-lambda-sqs-event-source-processes-and-drains|_bootstrap#17|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__lambda__sqs: `cdk bootstrap` cannot create the toolkit StagingBucket, so the CDK Lambda/SQS event-source deploy check never starts

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the toolkit stack's StagingBucket is refused by the emulator's own S3.
AWS: `cdk bootstrap` creates the toolkit stack whose StagingBucket is an AWS::S3::Bucket in the caller's Region; the resource reaches CREATE_COMPLETE and the CLI exits 0. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: the StagingBucket row ends CREATE_FAILED with handler message "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." and HandlerErrorCode InvalidRequest, the bootstrap stack rolls back and `cdk bootstrap` exits 1 with deploymentErrorCode 'S3Bucket:InvalidRequest'.
Why: no CDK application can be deployed against the emulator outside us-east-1, so the Lambda/SQS event-source processing and draining behaviour is never exercised.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__lambda__sqs.cdk-deploy-lambda-sqs-event-source-processes-and-drains

## Evidence
cdk-deploy-lambda-sqs-event-source-processes-and-drains:
  expected: `cdk bootstrap` for the qualifier exits 0
  actual:   AssertionError: `cdk bootstrap` for qualifier 'q90722d76d' exited 1, expected 0 — StagingBucket (AWS::S3::Bucket) CREATE_FAILED: 'The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400)' (HandlerErrorCode: InvalidRequest)

## Steps to Reproduce
1. Point the CDK at the emulator with region us-west-2.
2. `cdk bootstrap --qualifier <q> aws://<account>/us-west-2`.
3. The toolkit stack rolls back on StagingBucket and the CLI exits 1.
