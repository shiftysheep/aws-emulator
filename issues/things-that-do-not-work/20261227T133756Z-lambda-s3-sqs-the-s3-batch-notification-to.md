Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.deploy-s3-batch-notification-multiple-lambda-targets-positive
Issue-Key: lambda__s3__sqs.deploy-s3-batch-notification-multiple-lambda-targets-positive|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# lambda__s3__sqs: the S3-batch-notification-to-multiple-Lambda-targets stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 1 failing check.

Cause 1 of 1: a stack declaring an AWS::S3::Bucket whose NotificationConfiguration fans one event out to several AWS::Lambda::Function targets never reaches CREATE_COMPLETE.
AWS: CreateStack on such a template creates the bucket, the functions, their AWS::Lambda::Permission grants and the bucket's notification configuration, and DescribeStacks settles CREATE_COMPLETE; GetBucketNotificationConfiguration then lists one LambdaFunctionConfiguration per target. Smithy: s3 CreateBucket carries no Region restriction and BucketNotificationConfiguration admits several LambdaFunctionConfiguration entries — nothing in the model refuses this template.
Emulator: the stack settles ROLLBACK_COMPLETE, so neither the bucket nor the notification wiring exists at the end of the deploy. The checks in sibling services whose stacks fail the same way report the bucket row CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<caller-region>' is wrong; expecting 'us-east-1'" (HTTP 400, HandlerErrorCode InvalidRequest); this check reports only the resulting stack status, so the per-resource reason is not recorded here. Hypothesis: the same S3 SigV4 credential-scope / bucket-Region gate is what fails the bucket row.
Why: a client cannot deploy S3-event fan-out to Lambda at all against the emulator — the deploy reports a generic rollback with no usable reason.
Fix: CloudFormation's AWS::S3::Bucket resource handler and the S3 SigV4 credential-scope / bucket-Region comparison it calls, plus the stack-event reason recorded for the failing resource. Related open issue 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md records the signing cause for cloudformation__s3 checks only; this check is not on its replay list.
Traces: lambda__s3__sqs.deploy-s3-batch-notification-multiple-lambda-targets-positive

## Evidence
lambda__s3__sqs.deploy-s3-batch-notification-multiple-lambda-targets-positive:
  expected: stack CREATE_COMPLETE, then GetBucketNotificationConfiguration lists one LambdaFunctionConfiguration per declared target
  actual:   AssertionError: Stack <name> ended in ROLLBACK_COMPLETE

## Steps to Reproduce
In a Region other than us-east-1, CreateStack on a template declaring an AWS::S3::Bucket (BucketName from a parameter) whose NotificationConfiguration routes s3:ObjectCreated:* to two or more AWS::Lambda::Function targets with matching AWS::Lambda::Permission resources; DescribeStacks reports ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
