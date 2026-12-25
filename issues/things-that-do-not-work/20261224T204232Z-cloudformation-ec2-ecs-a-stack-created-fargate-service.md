Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ecs.deploy-cfn-fargate-service-later-failure-rollback-releases-task-enis
Issue-Key: cloudformation__ec2__ecs.deploy-cfn-fargate-service-later-failure-rollback-releases-task-enis|run#13|AssertionError|assert counts == [(1, 1)], f"control service (desired, running): {counts!r}"
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# cloudformation__ec2__ecs: a stack-created Fargate service reaches CREATE_COMPLETE with runningCount 0 — its task never reaches RUNNING, so the rollback-releases-task-ENIs scenario is never gradeable

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServices

## Description
Cause 1 of 1: an AWS::ECS::Service created by a stack settles the stack at CREATE_COMPLETE, but the service it created never places a running task.

AWS: the Smithy model (ECS DescribeServices -> Services -> Service) carries desiredCount and runningCount as plain integers and says nothing about convergence; recorded behavior is the requirement here. Against real AWS the control stack (a VPC, internet gateway, route table, public subnet, security group, ECS cluster, FARGATE/awsvpc task definition and an AWS::ECS::Service with DesiredCount 1 and AssignPublicIp ENABLED) reaches CREATE_COMPLETE and DescribeServices then reports (desiredCount, runningCount) = (1, 1), with exactly one task whose attachments carry a networkInterfaceId, and EC2 reports that one ENI in the stack's subnet behind the stack's security group in state in-use.

Emulator: the stack reaches CREATE_COMPLETE, but DescribeServices on the stack-created service reports (desiredCount, runningCount) = (1, 0) — AssertionError: control service (desired, running): [(1, 0)]. The task is never placed, so there is no task ENI to find and the whole later-failure/rollback leg (which exists to prove the rolled-back stack RELEASES those task ENIs) can never run.

Why: a client that deploys an ECS service through CloudFormation and waits on CREATE_COMPLETE believes its service is serving; every downstream read — runningCount, ListTasks, the task's ENI, anything reached through that ENI — contradicts the stack status. It also makes stack rollback untestable: there is nothing attached to release.

Fix: the ECS service reconciliation that turns a created service's desiredCount into placed tasks (and the ENI attachment that a FARGATE/awsvpc task's placement creates in the named subnet and security group) when the service was created by the CloudFormation resource handler, not by a direct CreateService call.

Related but not covering: 20261111T111216Z-cloudformation-ecs-2-net-new-causes-aws-ecs-cluster-in.md reports DescribeServices answering MISSING for a stack-created Fargate service under the cloudformation__ecs heading; here the service IS described and merely never runs a task, and that issue does not carry this check's replay key.

Traces: cloudformation__ec2__ecs.deploy-cfn-fargate-service-later-failure-rollback-releases-task-enis.

## Evidence
Suite report, ### cloudformation__ec2__ecs:
  [mismatch] cloudformation__ec2__ecs.deploy-cfn-fargate-service-later-failure-rollback-releases-task-enis
  File "check_cloudformation__ec2__ecs_deploy_cfn_fargate_service_later_failure_rollback_releases_task_enis.py", line 178, in run
    assert counts == [(1, 1)], f"control service (desired, running): {counts!r}"
  AssertionError: control service (desired, running): [(1, 0)]

Expected: [(1, 1)] — the stack-created service runs the one task it desires, with one in-use ENI in the stack's subnet behind the stack's security group.
Actual: [(1, 0)] — desired is honoured, running stays zero; no task and therefore no task ENI exists.

## Steps to Reproduce
1. CreateStack with a template containing AWS::EC2::VPC, InternetGateway, VPCGatewayAttachment, RouteTable, default Route, a public Subnet, a SecurityGroup with egress 443, AWS::ECS::Cluster, an AWS::ECS::TaskDefinition (RequiresCompatibilities FARGATE, NetworkMode awsvpc, Cpu 256, Memory 512) and an AWS::ECS::Service with LaunchType FARGATE, DesiredCount 1 and AwsvpcConfiguration AssignPublicIp ENABLED.
2. Wait for the stack to settle: it reaches CREATE_COMPLETE.
3. Call DescribeServices on the stack's cluster/service physical ids and read (desiredCount, runningCount).
4. Observed (1, 0); AWS returns (1, 1). ListTasks with desiredStatus RUNNING is likewise empty.
