Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam__s3.e2e-eventbridge-ecs-task-trigger-debugging-lifecycle
Issue-Key: ecs__events__iam__s3.e2e-eventbridge-ecs-task-trigger-debugging-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# ecs__events__iam__s3: the eventbridge-ecs-task stack rolls back instead of reaching CREATE_COMPLETE, so the whole EventBridge→ECS task lifecycle is never exercised

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: deploying the eventbridge-ecs-task template (an AWS::S3::Bucket + bucket policy, a log group, a security group, two IAM roles with policies, an ECS cluster, a Fargate task definition and a cron AWS::Events::Rule with an ECS target) ends in ROLLBACK_COMPLETE, so phase 1 of 4 of the check fails and the EventBridge→ECS trigger/debugging lifecycle behind it is never reached.

  AWS: Smithy (s3): CreateBucket is `PUT /{Bucket}` with success code 200 and models only `BucketAlreadyExists`/`BucketAlreadyOwnedByYou` (409) as errors; on AWS every resource of this template creates and the stack reaches CREATE_COMPLETE, with the Outputs (DeploymentBucketName, TaskLogGroupName, EcsClusterName, TaskDefinitionArn, EventBridgeRuleName) available to the next phase. Where a SigV4 credential scope really does disagree with the endpoint's region, AWS answers HTTP 400 `AuthorizationHeaderMalformed` with the fixed sentence "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'" — the two regions coming from the request's scope and from the receiving endpoint — and a correctly addressed, correctly signed request can never produce it.
  Emulator: the stack settles ROLLBACK_COMPLETE ('[phase 1/4 deploy] stack sim2real-ebecs-e2e-<id> reached ROLLBACK_COMPLETE, not CREATE_COMPLETE'). The failing resource reason is not surfaced by this check, but the template's first resource is an AWS::S3::Bucket (DeploymentBucket), and two sibling checks in this same replay that DO surface the resource-level reason for an AWS::S3::Bucket show it refused with S3 400 AuthorizationHeaderMalformed "the region 'us-west-2' is wrong; expecting 'us-east-1'" (see cloudwatch__events__lambda__logs__s3__ses.cdk-scheduled-report-email-workflow and the cdk bootstrap StagingBucket failure under cloudformation__events__sqs). Hypothesis: this stack rolls back for the same reason — the CloudFormation AWS::S3::Bucket provider addresses the global/us-east-1 S3 endpoint while signing with the stack's own region, or the S3 front door derives the expected scope region from the request host and defaults it to us-east-1.
  Why: a client cannot deploy this estate at all; CreateStack is accepted and then silently rolled back, so every downstream read (cluster, task definition, rule, bucket) 404s and nothing that depends on a stack containing an S3 bucket can be built in a non-us-east-1 region.
  Fix: first the S3 client/endpoint resolution the CloudFormation AWS::S3::Bucket resource provider uses for Create and for the rollback Delete (and/or the S3 front door's credential-scope region check, which must take the expected region from the request rather than defaulting to us-east-1); then re-deploy this template and, if a different resource is the one that fails, the provider that reports it.
  Traces: ecs__events__iam__s3.e2e-eventbridge-ecs-task-trigger-debugging-lifecycle.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), check ecs__events__iam__s3.e2e-eventbridge-ecs-task-trigger-debugging-lifecycle, verdict mismatch:

AssertionError: [phase 1/4 deploy] stack sim2real-ebecs-e2e-f03e1a1d31ff reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE — read its stack events for the failure

Expected on AWS: StackStatus CREATE_COMPLETE for the inlined deployments/eventbridge-ecs-task/template.json (DeploymentBucket AWS::S3::Bucket, DeploymentBucketPolicy, TaskLogGroup, TaskSecurityGroup, ScheduledTaskRunRole(+DefaultPolicy), EventBridgeRole(+DefaultPolicy), ScheduledTaskCluster, TaskDefinition, MonthlyRule), then phases 2-4 grade the EventBridge→ECS trigger and its debugging lifecycle.

Corroborating evidence for the attributed cause, from the same replay (resource-level reasons surfaced by sibling checks on AWS::S3::Bucket resources): `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)"`. The stack name and the per-run ids are not part of the requirement.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region (us-west-2).
2. CreateStack with deployments/eventbridge-ecs-task/template.json (parameters VpcId, SubnetIds, S3Location), then poll DescribeStacks.
3. Observe StackStatus ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. Call DescribeStackEvents on that stack and read the CREATE_FAILED row: the AWS::S3::Bucket resource (DeploymentBucket) is refused with S3 400 AuthorizationHeaderMalformed naming us-west-2 wrong and us-east-1 expected.
5. Contrast with a direct s3:CreateBucket from a us-west-2-signed client (LocationConstraint us-west-2), which succeeds.
