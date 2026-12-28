Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__firehose__s3.cfn-deploy-eventbridge-firehose-s3-pipeline events__firehose__s3.cfn-deploy-firehose-role-missing-trust-fails-delivery events__firehose__s3.cfn-deploy-firehose-role-trust-policy
Issue-Key: events__firehose__s3.cfn-deploy-eventbridge-firehose-s3-pipeline|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: events__firehose__s3.cfn-deploy-firehose-role-missing-trust-fails-delivery|_deploy_cfn#17|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: events__firehose__s3.cfn-deploy-firehose-role-trust-policy|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# events__firehose__s3: every CloudFormation deploy in this service rolls back — a template whose first resource is an AWS::S3::Bucket never reaches CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: all three CloudFormation deploys of this service end in ROLLBACK_COMPLETE. Each template's first resource is an AWS::S3::Bucket (`{"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name>}}}`) followed by a Firehose delivery role and a delivery stream, and none of the EventBridge→Firehose→S3 behaviour behind the deploy is ever graded.

  AWS: Smithy (s3): CreateBucket is `PUT /{Bucket}` with success code 200 and models only `BucketAlreadyExists` (409) and `BucketAlreadyOwnedByYou` (409) as errors; with a valid template every resource creates and the stack reaches CREATE_COMPLETE, after which the checks grade delivery (and, for the negative check, that the bad-trust role's stream fails delivery). AWS answers HTTP 400 `AuthorizationHeaderMalformed` only when the request's SigV4 credential-scope region disagrees with the region of the endpoint that received it, with the fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'" (the two regions come from the request's scope and the receiving endpoint).
  Emulator: all three stacks settle ROLLBACK_COMPLETE. These checks do not surface the failing resource's reason, but two sibling checks in the same replay that do (cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-workflow, and the cdk bootstrap StagingBucket under cloudformation__events__sqs) show an AWS::S3::Bucket resource failing with `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...) ..."` and HandlerErrorCode InvalidRequest, with the rollback Delete refused identically. Hypothesis: the same cause here — the CloudFormation AWS::S3::Bucket provider addresses the global/us-east-1 S3 endpoint while signing with the stack's own region, and/or the S3 front door derives the expected credential-scope region from the request host and defaults it to us-east-1. Direct boto3 S3 calls in us-west-2 succeed against this same emulator, so the refusal is confined to the CloudFormation-internal S3 path.
  Why: a client cannot provision any stack that contains an S3 bucket outside us-east-1: CreateStack is accepted, then every resource is rolled back, and the reason blames the caller's own correct region. All downstream reads (bucket, delivery stream, rule) then 404.
  Fix: the S3 client/endpoint resolution the CloudFormation AWS::S3::Bucket resource provider uses on Create and on the rollback Delete (address the stack's region's S3 endpoint, signed with that region's credential scope), and/or the S3 front door's credential-scope region check, which must take the expected region from the request instead of defaulting to us-east-1. After that, re-deploy these three templates and attribute any remaining rollback to the resource DescribeStackEvents then names.
  Traces: events__firehose__s3.cfn-deploy-eventbridge-firehose-s3-pipeline, events__firehose__s3.cfn-deploy-firehose-role-missing-trust-fails-delivery, events__firehose__s3.cfn-deploy-firehose-role-trust-policy.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), three checks, all verdict mismatch, all failing in their `_deploy_cfn` helper:

- cfn-deploy-eventbridge-firehose-s3-pipeline: AssertionError: Stack sim2real-xsvc-stk-88e1eea43877 ended in ROLLBACK_COMPLETE
- cfn-deploy-firehose-role-missing-trust-fails-delivery: AssertionError: Stack sim2real-xsvc-stk-980be8196140 ended in ROLLBACK_COMPLETE (on the GOOD template, before the negative leg)
- cfn-deploy-firehose-role-trust-policy: AssertionError: Stack sim2real-xsvc-stk-ec9def0ac8f4 ended in ROLLBACK_COMPLETE

Expected on AWS: StackStatus CREATE_COMPLETE for each (each template is Bucket + FirehoseRole + delivery stream, plus an EventBridge rule in the pipeline check).

Resource-level reason recorded for the same resource type elsewhere in this replay: `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: ...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)`. Stack names, bucket names and request ids are per-run values, not requirements.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region (us-west-2).
2. CreateStack with `{"Resources": {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique>"}}, "FirehoseRole": {...}, "Stream": {"Type": "AWS::KinesisFirehose::DeliveryStream", ...}}}` and poll DescribeStacks.
3. Observe StackStatus ROLLBACK_COMPLETE rather than CREATE_COMPLETE.
4. DescribeStackEvents on that stack: the AWS::S3::Bucket row is CREATE_FAILED with the S3 400 AuthorizationHeaderMalformed reason naming us-west-2 wrong and us-east-1 expected, and the rollback delete of that bucket is refused the same way.
5. Contrast with s3:CreateBucket issued directly by a us-west-2-signed client (LocationConstraint us-west-2): it succeeds.
