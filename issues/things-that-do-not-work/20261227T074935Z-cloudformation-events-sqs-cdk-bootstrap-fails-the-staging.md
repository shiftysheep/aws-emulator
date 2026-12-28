Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__events__sqs.deploy-cdk-eventbridge-rule-sqs-target-pattern-match-delivers-mismatch-withholds
Issue-Key: cloudformation__events__sqs.deploy-cdk-eventbridge-rule-sqs-target-pattern-match-delivers-mismatch-withholds|_bootstrap#14|AssertionError|assert r.returncode == 0, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# cloudformation__events__sqs: `cdk bootstrap` fails — the staging AWS::S3::Bucket create is refused 400 AuthorizationHeaderMalformed ('the region us-west-2 is wrong; expecting us-east-1')

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CDK bootstrap stack cannot be deployed, because creating its AWS::S3::Bucket staging bucket is refused with an S3 SigV4 credential-scope error that says the request's own region is wrong and names us-east-1 as the expected one. Every CDK-based check of this service is blocked before it gets to exercise any EventBridge behaviour.

  AWS: Smithy (s3): CreateBucket is `PUT /{Bucket}` with success code 200 and models only `BucketAlreadyExists` (409) and `BucketAlreadyOwnedByYou` (409) as errors; a CreateBucket signed with the caller's own region in its credential scope and sent to that region's S3 endpoint succeeds, so CloudFormation records CREATE_COMPLETE for the AWS::S3::Bucket resource and the CDKToolkit stack reaches CREATE_COMPLETE (`cdk bootstrap` exits 0). AWS answers HTTP 400 `AuthorizationHeaderMalformed` only when the credential-scope region disagrees with the region of the endpoint that received the request; its message is the fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", whose two variable parts are the region in the request's SigV4 credential scope and the region of the receiving endpoint. A request signed for, and addressed to, one and the same region can never produce it.
  Emulator: the bootstrap stack's StagingBucket resource fails and the whole bootstrap rolls back. The resource reason relays `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: ..., Extended Request ID: ...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' ..." (RequestToken: ..., HandlerErrorCode: InvalidRequest)` — so the rollback Delete of the same bucket is refused identically. The check's client region is the suite's default region (us-west-2 in this run), and plain boto3 S3 calls against the same emulator in that region succeed elsewhere in this suite, so the mismatch is introduced on the CloudFormation-internal S3 path: the resource provider addresses the global/us-east-1 S3 endpoint (or the S3 front door derives the expected region from the request host) while the request is signed with the stack's region scope.
  Why: nothing that uses the CDK can be deployed at all — `cdk bootstrap` is the first step of every CDK app, so a client gets a hard 400 on bootstrap and never reaches the stack it wanted. Worse, the error text tells the client its own correct region is wrong, which sends a user debugging their credentials or AWS_REGION instead of the service.
  Fix: the S3 client/endpoint resolution the CloudFormation AWS::S3::Bucket resource provider uses when it creates and deletes a bucket (it must address the stack's own region's S3 endpoint, signed with that same region's credential scope), and/or the S3 front door's credential-scope region check, which must take the expected region from the request's own region rather than defaulting to us-east-1. Note the same shape of defect is already filed for another service in 20261225T070118Z-ecr-public-the-blanket-us-east-1-sigv4.md (ECR Public's blanket us-east-1 SigV4-scope gate); that issue is a different service and does not cover this one.
  Traces: cloudformation__events__sqs.deploy-cdk-eventbridge-rule-sqs-target-pattern-match-delivers-mismatch-withholds.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), check cloudformation__events__sqs.deploy-cdk-eventbridge-rule-sqs-target-pattern-match-delivers-mismatch-withholds, verdict mismatch.

Expected: `cdk bootstrap` exits 0 (CDKToolkit stack CREATE_COMPLETE, StagingBucket CREATE_COMPLETE), after which the check deploys the EventBridge-rule/SQS-target app and grades pattern match vs withhold.

Actual: AssertionError: cdk bootstrap failed rc=1: '1/StagingBucket  (AWS::S3::Bucket StagingBucket)\n  Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: E92537602EB7FF77, Extended Request ID: edf34c...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: 0F2CF7C62F0F35B0, ...) (SDK Attempt Count: 1)" (RequestToken: baca38c0-f817-2f5e-15de-30ea54847550, HandlerErrorCode: InvalidRequest)'

(The request ids, extended request ids and request token above are per-run values and are not part of the requirement; the HTTP status 400, the error code AuthorizationHeaderMalformed and the sentence with its two region placeholders are.)

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, and point a client at it with region us-west-2 (the suite's default region — any region other than us-east-1 reproduces it).
2. Run `cdk bootstrap` against the emulator (the check does this before deploying its app).
3. Observe the CDKToolkit stack: the StagingBucket (AWS::S3::Bucket) resource fails with HandlerErrorCode InvalidRequest and a reason relaying S3 400 AuthorizationHeaderMalformed "the region 'us-west-2' is wrong; expecting 'us-east-1'", the rollback Delete of that bucket is refused the same way, and the cdk CLI exits 1.
4. For contrast, call s3:CreateBucket directly with a us-west-2-signed boto3 client (with CreateBucketConfiguration.LocationConstraint=us-west-2): it succeeds, showing the refusal is introduced on the CloudFormation-internal S3 path, not on every S3 request.
