Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sns__sqs.refarch-s3ev-e2e-diagnose-s3-event-notification-break-lifecycle
Issue-Key: lambda__s3__sns__sqs.refarch-s3ev-e2e-diagnose-s3-event-notification-break-lifecycle|phase#8|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# lambda__s3__sns__sqs: the S3-event-notification reference stack ends ROLLBACK_COMPLETE, so the diagnose-a-broken-notification lifecycle never gets past its deploy phase

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 1 failing check.

Cause 1 of 1: the reference stack that wires an AWS::S3::Bucket to SNS, SQS and Lambda never reaches CREATE_COMPLETE, so the lifecycle fails in phase 1 of 4 and none of the diagnostic phases run.
AWS: CreateStack on that template creates the bucket, the topic, the queue and its policy, the function and its permission, and the bucket's NotificationConfiguration, and DescribeStacks settles CREATE_COMPLETE; the later phases then break one link deliberately and observe the diagnosis. Smithy: nothing in the s3, sns, sqs or lambda models refuses this template.
Emulator: DescribeStacks settles ROLLBACK_COMPLETE and the check stops with '[phase 1/4 deploy] stack <name> reached ROLLBACK_COMPLETE, not CREATE_COMPLETE'. Sibling services whose stacks fail this way record the AWS::S3::Bucket row CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<caller-region>' is wrong; expecting 'us-east-1'" (HTTP 400, HandlerErrorCode InvalidRequest); this check records only the stack status. Hypothesis: the same S3 SigV4 credential-scope / bucket-Region gate fails the bucket row here.
Why: a client cannot stand up the S3-event-notification reference architecture, and every troubleshooting step built on top of it is unreachable.
Fix: CloudFormation's AWS::S3::Bucket resource handler and the S3 SigV4 credential-scope / bucket-Region comparison it calls, plus the per-resource failure reason surfaced in stack events. Related open issue 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md records the signing cause for cloudformation__s3 checks only and does not carry this check's replay key.
Traces: lambda__s3__sns__sqs.refarch-s3ev-e2e-diagnose-s3-event-notification-break-lifecycle

## Evidence
lambda__s3__sns__sqs.refarch-s3ev-e2e-diagnose-s3-event-notification-break-lifecycle:
  expected: phase 1/4 deploy reaches CREATE_COMPLETE
  actual:   AssertionError: [phase 1/4 deploy] stack <name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE — read its stack events for the resource that failed

## Steps to Reproduce
In a Region other than us-east-1, CreateStack on the S3-event-notification reference template (AWS::S3::Bucket with a NotificationConfiguration to an AWS::SNS::Topic and an AWS::SQS::Queue, plus an AWS::Lambda::Function and its permission); DescribeStacks reports ROLLBACK_COMPLETE instead of CREATE_COMPLETE and DescribeStackEvents shows the bucket resource as the first failure.
