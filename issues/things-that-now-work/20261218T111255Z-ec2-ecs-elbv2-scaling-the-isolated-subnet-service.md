Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# ec2__ecs__elbv2: scaling the isolated-subnet service up never produces a stopped task, so the no-egress pull-failure vs public-twin differential reaches no verdict

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: an ECS service scaled from 0 to 1 in subnets with no internet egress never yields a task that settles, so neither the image-pull failure nor the unchanged target-group health is ever observable, and the public-subnet control that must succeed is never reached either.

AWS:      recorded behavior only. In an isolated VPC (no IGW/NAT) a Fargate task whose image is a public registry reference cannot pull: DescribeTasks for the service's STOPPED task reports stopCode 'TaskFailedToStart' and a stoppedReason beginning with 'CannotPullContainerError' (fixed prefix; the remainder names the image and the transport failure), DescribeServices reports desiredCount 1 with runningCount 0, and DescribeTargetHealth for the service's target group never reports a target in state 'healthy'. The same task definition run in a public subnet with assignPublicIp ENABLED reaches lastStatus 'RUNNING'.
Emulator: the check is killed at its 60 s budget ('the check timed out: its process outlived its 60s budget and was killed') with nothing graded. The service's task never appears under ListTasks(desiredStatus='STOPPED') with lastStatus STOPPED, so the pull failure, the desired/running pair and the target-health observation are never served, and the public twin's RUNNING assertion is never reached.
Why:      a client cannot distinguish a network-isolated deployment from a working one: the task neither starts nor fails, so no stopCode/stoppedReason diagnosis is available, nothing tells an operator that the subnet has no egress, and automation that waits for a failed start hangs instead of rolling back.
Fix:      the Fargate task lifecycle for a task that cannot pull its image — RunTask/UpdateService placement must drive the task to STOPPED with stopCode 'TaskFailedToStart' and a 'CannotPullContainerError...' stoppedReason when its subnets have no route to the registry, and leave the service's runningCount at 0 and its target group with no healthy target.
Traces:   failing check ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers. The suite marked this check neither ALREADY FILED nor OWNED. Related open issues cover different surfaces and do not carry it: 20261217T010516Z-codedeploy-ec2-ecs-elbv2-iam-an-ecs-all-at-once-blue-green-codedeploy.md (blue/green cutover) and 20261216T164816Z-cloudwatch-ecr-ecs-2-net-new-causes-a.md (a Fargate RunTask task never settling to RUNNING under the cloudwatch__ecr__ecs heading).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 876/1109 passed (79.0%), 171 mismatched, 62 errored, bootstrap_signal false. Service heading `### ec2__ecs__elbv2`: 9/10 (90%), 1 failed — the check below, carrying no ALREADY FILED / OWNED marker.

[mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): after UpdateService(desiredCount=1) on the rolling service in the isolated subnets — DescribeTasks of the STOPPED task reports stopCode 'TaskFailedToStart' and a stoppedReason starting with 'CannotPullContainerError'; DescribeServices reports (desiredCount, runningCount) == (1, 0); DescribeTargetHealth never reports state 'healthy'; and the RunTask twin in the public subnet reaches lastStatus 'RUNNING'.
  Actual (emulator): nothing graded — the poll `_poll(_stopped, bool, timeout_s=720, interval_s=15, description="the service's first task stopped")` never observes a task with lastStatus STOPPED, so the process is killed before any assertion runs.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Build an isolated VPC (10.0.0.0/16) with subnets that have no internet gateway or NAT route, a security group, an ECS cluster with FARGATE/FARGATE_SPOT capacity providers, an execution role with AmazonECSTaskExecutionRolePolicy and a task role.
3. RegisterTaskDefinition: FARGATE, awsvpc, cpu 256 / memory 512, one container `app` using a public registry image (public.ecr.aws/docker/library/nginx:1.30) publishing TCP 80.
4. Create an internal ALB in those subnets with an IP target group (HTTP 80, health check '/') and a listener forwarding to it; CreateService at desiredCount 0 wired to that target group.
5. Add a public subnet (IGW + 0.0.0.0/0 route) and RunTask the same revision there with assignPublicIp ENABLED as the control.
6. UpdateService(desiredCount=1) on the isolated service and poll ListTasks(desiredStatus='STOPPED') + DescribeTasks for the stopped task, while polling DescribeTargetHealth for the target group.
7. Observed: no task ever reaches lastStatus STOPPED (and the control's RUNNING is never checked); the check is killed at its budget with no verdict.
