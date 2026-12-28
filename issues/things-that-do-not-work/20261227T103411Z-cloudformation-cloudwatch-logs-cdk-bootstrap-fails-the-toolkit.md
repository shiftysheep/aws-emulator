Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch__logs.cdk-deploy-log-metric-filter-alarm-ignores-non-matching-events
Issue-Key: cloudformation__cloudwatch__logs.cdk-deploy-log-metric-filter-alarm-ignores-non-matching-events|_bootstrap#10|AssertionError|assert done.returncode == 0, (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudformation__cloudwatch__logs: `cdk bootstrap` fails — the toolkit StagingBucket's AWS::S3::Bucket create is refused 400 AuthorizationHeaderMalformed ("the region 'us-west-2' is wrong; expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket (AWS::S3::Bucket resource handler during CreateStack)

## Description
Cause 1 of 1: the CDK toolkit stack cannot be deployed, because creating its StagingBucket (AWS::S3::Bucket) is refused by the emulator's own S3 with a SigV4 credential-scope error that declares the caller's own region wrong and names us-east-1 as the expected one. The rollback Delete of the bucket the handler had already created is refused identically, so the resource ends CREATE_FAILED with HandlerErrorCode InvalidRequest and `cdk bootstrap` exits 1 — the check never gets as far as the log-metric-filter/alarm behaviour it exists to grade.

  AWS: Smithy (s3): CreateBucket is PUT /{Bucket} with success code 200 and models exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409). A CreateBucket signed with the caller's own region in its SigV4 credential scope and sent to that region's S3 endpoint succeeds, so CloudFormation records CREATE_COMPLETE for the AWS::S3::Bucket resource and the CDKToolkit stack reaches CREATE_COMPLETE (cdk bootstrap exits 0). AWS answers HTTP 400 AuthorizationHeaderMalformed only when the credential-scope region disagrees with the region of the endpoint that received the request, and its message is the fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'" — the two variable parts are the region in the request's credential scope and the region of the receiving endpoint, both taken from the request. A request signed for, and addressed to, one and the same region can never produce it.
  Emulator: the StagingBucket resource fails and the bootstrap stack rolls back. The resource reason relays `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' ..." (HandlerErrorCode: InvalidRequest)`. The client's region is the suite's default region, and plain SDK S3 calls in that same region succeed elsewhere in this suite, so the refusal is introduced on the CloudFormation-internal S3 path. Hypothesis: the AWS::S3::Bucket resource provider addresses a global/us-east-1 S3 endpoint while signing with the stack's region scope, or the S3 front door's credential-scope check defaults the expected region to us-east-1 instead of deriving it from the receiving endpoint.
  Why: nothing that uses the CDK can be deployed — bootstrap is the first step of every CDK app, so the client gets a hard 400 and never reaches the stack it wanted. The message also tells the client its own correct region is wrong, sending a user to debug credentials or AWS_REGION instead of the service.
  Fix: the S3 client/endpoint resolution used by the CloudFormation AWS::S3::Bucket resource handler for its Create and Delete calls (it must address the stack's own region's S3 endpoint and sign with that same region's credential scope), and/or the S3 front door's credential-scope region gate, which must take the expected region from the receiving endpoint's region rather than defaulting to us-east-1.
  Note: the same shape of defect is filed for other service headings, e.g. 20261227T074935Z-cloudformation-events-sqs-cdk-bootstrap-fails-the-staging.md and 20261227T075506Z-cloudformation-ecr-iam-lambda-logs-s3-ss-cloudformation-ecr-iam-lambda-logs-s3-ssm-the.md; those are different services and do not cover this check, which the replay did not mark as owned.
  Traces: cloudformation__cloudwatch__logs.cdk-deploy-log-metric-filter-alarm-ignores-non-matching-events.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), check cloudformation__cloudwatch__logs.cdk-deploy-log-metric-filter-alarm-ignores-non-matching-events, verdict mismatch.

Expected: `cdk bootstrap` exits 0 (CDKToolkit stack CREATE_COMPLETE, StagingBucket CREATE_COMPLETE), after which the check deploys the log-metric-filter + alarm app and grades that a non-matching log line leaves the alarm OK while a contrast filter matching the same lines alarms.

Actual: AssertionError: `cdk bootstrap` exited 1; output tail '2/StagingBucket  (AWS::S3::Bucket StagingBucket)\n  Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: E02C1C642914E932, Extended Request ID: 4b6fdc...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: 776F9665B19C963C, ...) (SDK Attempt Count: 1)" (RequestToken: 53b8e2fa-31a9-724d-c962-87dbc4a4c2ff, HandlerErrorCode: InvalidRequest)'

(The request ids, extended request ids and request token above are per-run values and are not part of the requirement; the HTTP 400, the error code AuthorizationHeaderMalformed and the sentence with its two region placeholders are. The concrete regions shown are the run's client region and the wrongly-expected default.)

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, and point a client at it with a region other than us-east-1 (the suite's default region, us-west-2 in this run).
2. Run `cdk bootstrap` against the emulator.
3. Observe the CDKToolkit stack: the StagingBucket (AWS::S3::Bucket) resource ends CREATE_FAILED with HandlerErrorCode InvalidRequest and a reason relaying S3 400 AuthorizationHeaderMalformed "the region 'us-west-2' is wrong; expecting 'us-east-1'", the rollback Delete of that same bucket is refused identically, and the cdk CLI exits 1.
4. For contrast, call s3:CreateBucket directly with an SDK client signed for the same region (CreateBucketConfiguration.LocationConstraint=<that region>): it succeeds, showing the refusal is introduced on the CloudFormation-internal S3 path rather than on every S3 request.
