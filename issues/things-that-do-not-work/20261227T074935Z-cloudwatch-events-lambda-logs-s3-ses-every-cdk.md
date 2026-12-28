Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-rule-config-workflow cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-workflow
Issue-Key: cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-rule-config-workflow|_deploy_cfn#8|AssertionError|raise AssertionError(
Issue-Key: cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-workflow|_deploy_cfn#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.eventbridge#AWSEvents com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.ses#SimpleEmailService
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# cloudwatch__events__lambda__logs__s3__ses: every CDK/CFN deploy of the scheduled-report stack rolls back — the AWS::S3::Bucket create is refused 400 AuthorizationHeaderMalformed ('the region us-west-2 is wrong; expecting us-east-1')

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack that contains an AWS::S3::Bucket never reaches CREATE_COMPLETE — the bucket resource fails with an S3 SigV4 credential-scope refusal that names the caller's own region as wrong and us-east-1 as expected, and the stack ends ROLLBACK_COMPLETE. Both scheduled-report checks of this service die in their deploy phase, so none of the EventBridge-schedule / Lambda / Logs / SES behaviour behind it is ever exercised.

  AWS: Smithy (s3): CreateBucket is `PUT /{Bucket}` with success code 200 and models only `BucketAlreadyExists` (409) and `BucketAlreadyOwnedByYou` (409); a CreateBucket signed with the caller's own region credential scope and addressed to that region's S3 endpoint succeeds, so CloudFormation records CREATE_COMPLETE for the AWS::S3::Bucket resource and, with the rest of the template valid, CREATE_COMPLETE for the stack. AWS answers HTTP 400 `AuthorizationHeaderMalformed` only when the credential-scope region disagrees with the receiving endpoint's region; the message is the fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", with the signed region taken from the request's SigV4 scope and the expected region from the endpoint that received it.
  Emulator: the stack's Reports bucket (logical id Reports65402A0A, an AWS::S3::Bucket) fails with `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: ..., Extended Request ID: ...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..."` and the stack settles ROLLBACK_COMPLETE. The deploying client is signed for the suite's default region (us-west-2 here) and plain boto3 S3 calls in that region succeed against this same emulator elsewhere in the suite, so the divergence is on the CloudFormation-internal S3 path: the AWS::S3::Bucket provider addresses the global/us-east-1 S3 endpoint (or the S3 front door derives the expected region from the request host) while signing with the stack's region.
  Why: no CloudFormation or CDK template containing an S3 bucket can be deployed in any region other than us-east-1 — a client gets ROLLBACK_COMPLETE with a reason blaming its own (correct) region, which both blocks the deployment and misdirects debugging to the client's credentials/region configuration.
  Fix: the S3 client/endpoint resolution used by the CloudFormation AWS::S3::Bucket resource provider for Create and for the rollback Delete (it must address the stack's region's S3 endpoint with a credential scope for that same region), and/or the S3 front door's credential-scope region check, which must derive the expected region from the request rather than defaulting to us-east-1.
  Traces: cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-rule-config-workflow, cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-workflow.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), both checks verdict mismatch, both failing in `_deploy_cdk` -> `_deploy_cfn`:

- cdk-scheduled-report-email-rule-config-workflow: AssertionError: stack sim2real-xsvc-stk-e43bcc5f1ef2 ended in ROLLBACK_COMPLETE: Reports65402A0A=Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: 7722FF2C0AA9B28B, Extended Request ID: 970a2f...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: T[runcated]
- cdk-scheduled-report-email-workflow: AssertionError: stack sim2real-xsvc-stk-626df97c67a8 ended in ROLLBACK_COMPLETE: Reports65402A0A=Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: C8253B66FAC2EF4A, ...) (SDK Attempt Count: 1); ...

Expected on AWS: the stack reaches CREATE_COMPLETE (both checks then assert on the EventBridge schedule rule, the Lambda report writer, its log group and the SES send).

Stack names, request ids and the generated logical-id suffix are per-run values; the requirement is the 200 on CreateBucket / CREATE_COMPLETE on the resource, and — where a scope really does mismatch — the 400 AuthorizationHeaderMalformed with its fixed sentence and the two region values taken from the request and the endpoint.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region (us-west-2 — any non-us-east-1 region reproduces it).
2. CreateStack with any template that declares an AWS::S3::Bucket (the two checks synthesize the scheduled-report CDK app, whose Reports bucket is one), then poll DescribeStacks.
3. Observe StackStatus ROLLBACK_COMPLETE and, in DescribeStackEvents, the bucket resource CREATE_FAILED with reason `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)"`, plus the same refusal on the rollback delete of that bucket.
4. Contrast with a direct s3:CreateBucket from a us-west-2-signed client (LocationConstraint us-west-2), which succeeds.
