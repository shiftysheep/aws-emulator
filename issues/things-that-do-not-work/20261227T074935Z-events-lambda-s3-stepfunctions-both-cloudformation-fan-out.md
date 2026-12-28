Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__lambda__s3__stepfunctions.cfn-deploy-eventbridge-fanout-lambda-sfn-stack events__lambda__s3__stepfunctions.cfn-deploy-lambda-role-missing-events-permission-negative
Issue-Key: events__lambda__s3__stepfunctions.cfn-deploy-eventbridge-fanout-lambda-sfn-stack|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: events__lambda__s3__stepfunctions.cfn-deploy-lambda-role-missing-events-permission-negative|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# events__lambda__s3__stepfunctions: both CloudFormation fan-out deploys roll back — a stack containing an AWS::S3::Bucket (MarkerBucket) never reaches CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: both CloudFormation deploys of this service end in ROLLBACK_COMPLETE. Each template declares a MarkerBucket (`{"MarkerBucket": {"Type": "AWS::S3::Bucket"}}`) alongside the EventBridge rule, the Lambda target and the Step Functions state machine, so the fan-out behaviour (and the negative leg where the Lambda role lacks the events permission) is never graded.

  AWS: Smithy (s3): CreateBucket is `PUT /{Bucket}` with success code 200 and models only `BucketAlreadyExists`/`BucketAlreadyOwnedByYou` (409) as errors; on AWS these templates reach CREATE_COMPLETE and the checks then write marker objects into MarkerBucket and read the fan-out results. HTTP 400 `AuthorizationHeaderMalformed` is AWS's answer only when the SigV4 credential-scope region disagrees with the receiving endpoint's region — fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", the two regions taken from the request's scope and the endpoint.
  Emulator: both stacks settle ROLLBACK_COMPLETE with no resource reason surfaced by these checks; sibling checks in the same replay that do surface it for an AWS::S3::Bucket show `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)"` and HandlerErrorCode InvalidRequest, with the rollback Delete of that bucket refused identically. Hypothesis: the same cause — the CloudFormation AWS::S3::Bucket provider addresses the global/us-east-1 S3 endpoint while signing with the stack's own region, and/or the S3 front door derives the expected credential-scope region from the request host and defaults to us-east-1. Direct boto3 S3 calls in us-west-2 succeed against this emulator, so the refusal is confined to the CloudFormation-internal S3 path.
  Why: no stack containing an S3 bucket can be deployed outside us-east-1 — CreateStack is accepted and then rolled back wholesale, and the reason blames the caller's own correct region, so a client debugging it is sent to its credentials instead of the service.
  Fix: the S3 client/endpoint resolution the CloudFormation AWS::S3::Bucket resource provider uses on Create and on the rollback Delete, and/or the S3 front door's credential-scope region check (take the expected region from the request, not a us-east-1 default). Re-deploy both templates afterwards and attribute any remaining rollback to the resource DescribeStackEvents then names.
  Traces: events__lambda__s3__stepfunctions.cfn-deploy-eventbridge-fanout-lambda-sfn-stack, events__lambda__s3__stepfunctions.cfn-deploy-lambda-role-missing-events-permission-negative.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), both checks verdict mismatch, both failing in `_deploy_cfn`:

- cfn-deploy-eventbridge-fanout-lambda-sfn-stack: AssertionError: Stack sim2real-xsvc-stk-1aed333450fb ended in ROLLBACK_COMPLETE
- cfn-deploy-lambda-role-missing-events-permission-negative: AssertionError: Stack sim2real-xsvc-stk-61a26c133298 ended in ROLLBACK_COMPLETE

Both templates contain `"MarkerBucket": {"Type": "AWS::S3::Bucket"}`; the checks' own comments note they write marker objects into MarkerBucket after the deploy.

Expected on AWS: StackStatus CREATE_COMPLETE, then the EventBridge fan-out to the Lambda and the state machine is graded (and, for the negative check, the missing events permission is observed as a non-delivery).

Resource-level reason recorded for the same resource type elsewhere in this replay: `"The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)"`. Stack names and request ids are per-run values.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region (us-west-2).
2. CreateStack with a template declaring `"MarkerBucket": {"Type": "AWS::S3::Bucket"}` plus the EventBridge rule, Lambda and state machine, and poll DescribeStacks.
3. Observe StackStatus ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents: the AWS::S3::Bucket row is CREATE_FAILED with the S3 400 AuthorizationHeaderMalformed reason naming us-west-2 wrong and us-east-1 expected.
5. Contrast with a direct s3:CreateBucket from a us-west-2-signed client (LocationConstraint us-west-2), which succeeds.
