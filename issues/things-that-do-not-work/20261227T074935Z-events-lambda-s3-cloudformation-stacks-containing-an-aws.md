Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__lambda__s3.cfn-deploy-s3-lambda-notification events__lambda__s3.health-ev-e2e-health-eventbridge-csv-export-lifecycle
Issue-Key: events__lambda__s3.cfn-deploy-s3-lambda-notification|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: events__lambda__s3.health-ev-e2e-health-eventbridge-csv-export-lifecycle|phase#16|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# events__lambda__s3: CloudFormation stacks containing an AWS::S3::Bucket roll back, blocking the S3→Lambda notification deploy and the health-export lifecycle

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: both of this service's CloudFormation deploys end in ROLLBACK_COMPLETE. One template is ProcessorRole + ProcessorFunction + ProcessorInvokePermission + SourceBucket (AWS::S3::Bucket with a LambdaConfigurations NotificationConfiguration); the other is HealthEventBus + ExportBucket (AWS::S3::Bucket) + HealthRole. Neither check reaches the behaviour it grades (S3 notification → Lambda copy; the health-event CSV export lifecycle).

  AWS: Smithy (s3): CreateBucket is `PUT /{Bucket}` with success code 200 and models only `BucketAlreadyExists`/`BucketAlreadyOwnedByYou` (409); given a valid template AWS creates every resource and the stack reaches CREATE_COMPLETE, publishing the declared Outputs (BucketName/FunctionName/FunctionArn; EventBusName/EventBusArn/ExportBucketName/HealthRoleName/HealthRoleArn). HTTP 400 `AuthorizationHeaderMalformed` is AWS's answer only when the request's SigV4 credential-scope region disagrees with the receiving endpoint's region; its message is the fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", the two regions being the request's scope region and the endpoint's.
  Emulator: both stacks settle ROLLBACK_COMPLETE. The failing resource's reason is not surfaced by these two checks, but sibling checks in the same replay that do surface it for an AWS::S3::Bucket show `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)"` with HandlerErrorCode InvalidRequest, and the rollback Delete of the bucket refused identically. Hypothesis: the same cause — the CloudFormation AWS::S3::Bucket provider addresses the global/us-east-1 S3 endpoint while signing with the stack's own region, and/or the S3 front door derives the expected credential-scope region from the request host, defaulting it to us-east-1. Plain boto3 S3 traffic in us-west-2 succeeds against this emulator, so the refusal is confined to the CloudFormation-internal S3 path.
  Why: a client cannot deploy any stack with an S3 bucket outside us-east-1; CreateStack is accepted and then everything is rolled back, the reason blames the caller's own correct region, and every read of the stack's resources afterwards 404s.
  Fix: the S3 client/endpoint resolution the CloudFormation AWS::S3::Bucket resource provider uses on Create and on the rollback Delete, and/or the S3 front door's credential-scope region check (expected region must come from the request, not a us-east-1 default). Re-deploy both templates afterwards and attribute any remaining rollback to the resource DescribeStackEvents then names.
  Traces: events__lambda__s3.cfn-deploy-s3-lambda-notification, events__lambda__s3.health-ev-e2e-health-eventbridge-csv-export-lifecycle.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), both checks verdict mismatch:

- cfn-deploy-s3-lambda-notification: AssertionError: Stack sim2real-xsvc-stk-c175a1104596 ended in ROLLBACK_COMPLETE (template deployments/s3-lambda-notification-cfn.yaml: ProcessorRole, ProcessorFunction, ProcessorInvokePermission, SourceBucket).
- health-ev-e2e-health-eventbridge-csv-export-lifecycle: AssertionError: [phase 1/6 deploy] stack sim2real-scn-hev-e2e-f145ced06f38 reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE — read its stack events for the resource that failed (template deployments/health-export-preconditions/template.json: HealthEventBus, ExportBucket, HealthRole).

Expected on AWS: CREATE_COMPLETE for both, then the notification→Lambda copy assertions and the 6-phase health CSV export lifecycle.

Resource-level reason recorded for the same resource type elsewhere in this replay: `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)`. Stack and bucket names and request ids are per-run values.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region (us-west-2).
2. CreateStack with deployments/s3-lambda-notification-cfn.yaml (or any template declaring an AWS::S3::Bucket) and poll DescribeStacks.
3. Observe StackStatus ROLLBACK_COMPLETE rather than CREATE_COMPLETE.
4. DescribeStackEvents: the AWS::S3::Bucket row is CREATE_FAILED with the S3 400 AuthorizationHeaderMalformed reason naming us-west-2 wrong and us-east-1 expected; the rollback delete of that bucket is refused the same way.
5. Repeat with deployments/health-export-preconditions/template.json (EventBusName/ExportBucketName parameters) for the second check.
