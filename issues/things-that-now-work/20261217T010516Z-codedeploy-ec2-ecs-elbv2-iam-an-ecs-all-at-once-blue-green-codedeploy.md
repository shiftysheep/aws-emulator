Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# An ECS all-at-once blue/green CodeDeploy cutover never completes, so the primary task set is never pinned to the new revision

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1: the CodeDeploy ECS blue/green deployment does not progress to a terminal state.
AWS: an ECS blue/green deployment with an AllAtOnce traffic-shifting configuration creates a replacement task set, shifts the listener's traffic to it, and reaches `Succeeded`; GetDeployment reports the terminal status and DescribeServices then shows the PRIMARY task set pinned to the new task-definition revision. Smithy (codedeploy): CreateDeployment/GetDeployment model no behavior for the progression itself — recorded behavior only; the requirement is that the deployment reaches a terminal status and the primary task set follows.
Emulator: the cutover never finishes. The check's process outlives its 60s budget and is killed (`Error: the check timed out: its process outlived its 60s budget and was killed`); no terminal deployment status and no primary-task-set swap is observed.
Why: any client that drives an ECS blue/green release and waits for `Succeeded` — the CLI, CDK pipelines, CodePipeline deploy stages — blocks forever against the emulator instead of completing or failing.
Fix: the deployment lifecycle behind the codedeploy CreateDeployment/GetDeployment handlers and the ECS task-set state it drives (the replacement task set must become PRIMARY and the deployment must reach a terminal status).
Traces: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision.

## Evidence
Expected (AWS): GetDeployment eventually reports a terminal deployment status and DescribeServices reports the PRIMARY task set on the new task-definition revision.
Actual (emulator): the deployment never reaches a terminal state within the check's window — `Error: the check timed out: its process outlived its 60s budget and was killed`.

## Steps to Reproduce
1. Stand up an ECS service behind an ALB with a CODE_DEPLOY deployment controller and two target groups.
2. Register a CodeDeploy application and an ECS deployment group with an AllAtOnce traffic-shifting configuration.
3. Call CreateDeployment with a new task-definition revision and poll GetDeployment.
4. Observe the deployment never reaches a terminal status and the primary task set is never pinned to the new revision.
