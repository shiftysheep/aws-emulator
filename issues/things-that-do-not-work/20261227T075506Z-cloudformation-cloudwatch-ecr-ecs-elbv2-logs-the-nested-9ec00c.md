Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period
Issue-Key: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow|_deploy_cfn#21|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period|_deploy_cfn#21|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# cloudformation__cloudwatch__ecr__ecs__elbv2__logs: the nested-stack microservice platform parent settles ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the whole nested-stack workflow grades nothing

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This issue carries ONE net-new root cause under the cloudformation__cloudwatch__ecr__ecs__elbv2__logs heading, grounded in the two failing checks in trace_ids. The replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: the parent stack of a three-child nested-stack platform (network / service / observability children declared as AWS::CloudFormation::Stack with TemplateURL pointing at the child templates the check uploaded to S3) never reaches CREATE_COMPLETE — every deploy settles at ROLLBACK_COMPLETE, so not one leg of the workflow (children are real stacks, cross-stack references resolved, the service serves HTTP, structured log line, metric-filter datapoint, alarm period, update replaces the task not the service, parent blind to child drift, child-failure rollback, teardown) is reachable.

AWS: recorded behavior only — nested-stack provisioning is not described by any Smithy shape; the CloudFormation model describes CreateStack/DescribeStacks/DescribeStackEvents only. A parent template whose resources are AWS::CloudFormation::Stack children (each TemplateURL an S3 object the caller just uploaded, each child carrying the VPC/ALB/target-group/security-group, the ECS cluster + Fargate service + task definition and the ECR repository, and the log group + metric filter + alarm) reaches CREATE_COMPLETE: each child stack is created as its own stack, Fn::GetAtt Outputs.<name> on a child resolves, and DescribeStacks on the parent reports CREATE_COMPLETE.

Emulator: DescribeStacks on the parent reports StackStatus 'ROLLBACK_COMPLETE' for both scenarios; the check raises "Stack <name> ended in ROLLBACK_COMPLETE" at the deploy leg and every later leg is blocked. The suite report carries only the parent's terminal status, not the per-resource ResourceStatusReason, so the refusal's own code and message are not quoted here — re-run either check and read DescribeStackEvents on the parent and on each child stack id for the CREATE_FAILED row. Hypothesis (to be confirmed from that reason): the child TemplateURL fetch is the suspect — in this same replay the emulator's own S3 reads are refused with 400 AuthorizationHeaderMalformed, 'The authorization header is malformed; the region <signed region> is wrong; expecting <other region>' (see codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected, whose source-object read fails with exactly that, and the CDK StagingBucket failure under cloudformation__ecr__iam__lambda__logs__s3__ssm); these two checks upload their three child templates to S3 and hand CloudFormation their URLs, so a nested-stack template fetch that goes through the same internally-issued S3 read would fail the same way and roll the parent back.

Why: a client cannot deploy a nested-stack estate at all — the single most common way large CloudFormation/CDK applications are structured. The stack is reported rolled back for a template AWS accepts, and none of the behaviour that depends on it (cross-stack Outputs, the ALB serving the container, log/metric/alarm wiring, the declared alarm Period being echoed back) can be observed.

Fix: the CloudFormation AWS::CloudFormation::Stack (nested stack) path — the TemplateURL fetch and the child-stack create it drives — and, if the reason is the AuthorizationHeaderMalformed refusal above, the S3 request-authentication path that checks the SigV4 credential-scope region. Related open issue that does NOT cover this: 20261225T035842Z-cloudformation-cloudwatch-ecr-ecs-elbv2-logs-ecr-repositoryuri.md (ECR repositoryUri authority under the same heading) — it carries neither of these replay keys and its cause is reached only after the stack deploys.

Traces: the two check ids in trace_ids, as examples.

## Evidence
1. cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow — AssertionError: Stack <stack name> ended in ROLLBACK_COMPLETE (raised from the check's _deploy_cfn after polling DescribeStacks to a terminal status). Expected CREATE_COMPLETE.
2. cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period — AssertionError: Stack <stack name> ended in ROLLBACK_COMPLETE, same deploy leg, same parent template (platform-parent.yaml with platform-network.yaml / platform-service.yaml / platform-observability.yaml as children, all three uploaded to S3 by the check's bootstrap leg and passed as NetworkTemplateUrl/ServiceTemplateUrl/ObservabilityTemplateUrl parameters).
The stack names are per-run values. Both checks fail at the same leg with the same terminal status, which is why they are one cause.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the two check ids in trace_ids.
2. Minimal repro: PutObject a child template (e.g. {"Resources": {"Lg": {"Type": "AWS::Logs::LogGroup", "Properties": {"LogGroupName": "<name>"}}}}) into a bucket in the region the emulator serves, then CreateStack with a parent template whose single resource is {"Child": {"Type": "AWS::CloudFormation::Stack", "Properties": {"TemplateURL": "<the object's https URL>"}}}.
3. Poll DescribeStacks until terminal: AWS reports CREATE_COMPLETE and the child exists as its own stack; the emulator settles ROLLBACK_COMPLETE.
4. Call DescribeStackEvents on the parent and read the CREATE_FAILED row's ResourceStatusReason to capture the refusal the nested-stack path relayed.
