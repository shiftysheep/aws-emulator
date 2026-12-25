Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ec2__ecs__elbv2: an ECS Fargate service scaled up into isolated subnets never settles its task, so the stop-before-any-target-registers scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: after UpdateService raises desiredCount to 1 on a service whose awsvpc subnets have no route to any registry, the task never reaches a terminal state and the public twin never reaches RUNNING, so the check burns its whole budget without grading anything.

AWS: recorded behavior only (the ECS Smithy model types Task.lastStatus/stopCode/stoppedReason as strings and does not state the pull-failure outcome). Against real AWS the scaled-up task in the isolated subnets reaches lastStatus STOPPED with stopCode TaskFailedToStart and a stoppedReason naming CannotPullContainerError (measured ~300s, hence the check's 720s deadline), the target group never reports a healthy target, and the identical definition run in a public subnet reaches RUNNING (measured ~30s).

Emulator: neither outcome is produced. The check polls describe_target_health and the task's lastStatus and is killed at the suite's 60s process budget ("the check timed out: its process outlived its 60s budget and was killed") — the task sits in a non-terminal state indefinitely and the public twin never reports RUNNING, so no stopCode, no stoppedReason and no target-health transition is ever observable. No error code or non-2xx is involved; the divergence is non-convergence.

Why: a client scaling a service into a network that cannot reach its image gets no diagnosis at all — the task neither runs nor stops, so the operator never sees TaskFailedToStart/CannotPullContainerError and cannot distinguish an unreachable registry from a slow rollout. Conversely a task in a reachable subnet never reports RUNNING, so health-based automation (deployment circuit breakers, target registration, autoscaling) never fires.

Fix: the ECS task state machine that advances a placed awsvpc/FARGATE task to RUNNING when its image is reachable and to STOPPED with stopCode TaskFailedToStart and a CannotPullContainerError stoppedReason when it is not, together with the ELBv2 target registration/health reporting driven off those task transitions.

Related but not covering: 20261224T134339Z-ec2-ecs-elbv2-an-ecs-fargate-service-scaled.md and 20261219T150317Z / 20261219T224258Z describe the same surface, but none of them carries this check's replay key, so this failure is filed rather than assumed covered.

Traces: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

## Evidence
Suite report, ### ec2__ecs__elbv2:
  [mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: the isolated-subnet task reaches lastStatus STOPPED with stopCode TaskFailedToStart and a stoppedReason naming CannotPullContainerError, the target group reports no healthy target, and the public-subnet twin reaches RUNNING.
Actual: no task ever leaves its non-terminal state and the twin never reads RUNNING; the check is killed while still polling, so none of those observables exist.

## Steps to Reproduce
1. Build the estate: a VPC with isolated (no egress) subnets, an ALB with a target group, and an ECS Fargate service (desiredCount 0) in those isolated subnets.
2. RunTask the same task definition in a public subnet as a control twin.
3. UpdateService(cluster, service, desiredCount=1) on the isolated service.
4. Poll DescribeTasks for the new task's lastStatus/stopCode/stoppedReason and DescribeTargetHealth on the target group: the task never reaches STOPPED (or RUNNING) and the twin never reaches RUNNING.
