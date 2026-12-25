Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b

# ec2__ecs__elbv2: a Fargate service task in an isolated subnet never reaches STOPPED/TaskFailedToStart, so the scale-up check is killed at its replay budget with no verdict

> _Note: this issue was identified against the code base at commit `0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
ONE net-new root cause (Cause 1 of 1) observed on behavioral corpus simparity-behavioral-aws-v1 under the suite heading `### ec2__ecs__elbv2`. The failing check was not marked "ALREADY FILED" (no unimplemented scaffold stub blocks it) and was not marked "OWNED by" an open issue, so nothing already filed carries its replay key. It fails as a harness kill at the 60 s per-check budget: no assertion is reached, so none of the behavior it grades is exercised.

RELATED OPEN ISSUES, named so the fixer reconciles rather than duplicates: 20261217T071158Z-ec2-ecs-7-net-new-causes-managed-ebs.md owns the ec2__ecs failures, 20261217T011029Z-ec2-elbv2-8-net-new-causes-geneve-target.md and 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md own ec2__elbv2 target-health failures, and 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md owns another. None of them carries the check id below, and the heading `### ec2__ecs__elbv2` lists this as its only failure.

=== Cause 1 of 1: an ECS service task placed in a no-egress isolated subnet never terminates as a failed image pull, and the public control task never reaches RUNNING, so the check's STOPPED/RUNNING polls never converge ===
Failing check: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers

AWS: recorded behavior only (the ECS model binds no error to this path; the requirement is the task lifecycle the recording shows). The recording requires: with a Fargate service whose awsvpc subnets are PRIVATE_ISOLATED (no internet gateway, no NAT, no VPC endpoint) and whose task definition pulls a public-registry image, UpdateService to desiredCount 1 places a task that ends at lastStatus STOPPED with stopCode "TaskFailedToStart" and a stoppedReason beginning "CannotPullContainerError"; DescribeServices then reports desiredCount 1 with runningCount 0; the ALB target group behind that service reports no target in state "healthy" at any point while nothing runs; and the SAME task definition run by RunTask into a public subnet with an internet gateway, a 0.0.0.0/0 route and assignPublicIp ENABLED reaches lastStatus RUNNING. The service name, cluster name, task ARNs, subnet and VPC ids in any one run are generated and are not part of the requirement.

Emulator: the check produces no verdict at all — the replay reports "the check timed out: its process outlived its 60s budget and was killed". Every wait in the check is a poll over emulator answers: ListTasks(desiredStatus=STOPPED) + DescribeTasks polled up to 720 s at 15 s intervals for "the service's first task stopped", and DescribeTasks on the public twin polled up to 300 s for lastStatus in (RUNNING, STOPPED); DescribeTargetHealth is sampled inside the first loop. Hypothesis (the recording states the AWS outcome but neither it nor the model says which emulator state is missing, and the replay names no operation): the emulator never advances a Fargate task placed in an egress-less subnet to STOPPED with stopCode TaskFailedToStart — it has no notion of the image pull failing on the absent route — and/or the RunTask twin in the public subnet never advances to RUNNING, so whichever loop is first simply sleeps until the process is killed.

Why: the environment-fidelity contract a client depends on is that ECS task placement reflects the network it was placed in — a task with no path to the registry fails to start and is reported as such, a task with a route runs — and that a load balancer registers no healthy target while nothing is running. Against this emulator neither outcome is observable: a client that scales a service and waits on its tasks, or that distinguishes a pull failure from a healthy rollout, hangs instead of converging, and every assertion this check makes (stopCode, stoppedReason prefix, desired/running counts, the absence of a healthy target, and the public twin reaching RUNNING) is left unverified.

Fix: the ecs service crate's task state machine and its placement-time network evaluation — the RunTask/UpdateService path that must advance a task to STOPPED with stopCode TaskFailedToStart and a CannotPullContainerError stoppedReason when its subnets offer no route to the image registry, and to RUNNING when they do — together with the elbv2 target-health state that must stay un-healthy while no task runs. Identify which poll stalls first from the check's per-call output before changing anything.

Traces: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers (verdict: 60 s budget kill, no assertion reached; candidate stalls are the 720 s "the service's first task stopped" poll over ListTasks/DescribeTasks and the 300 s "the public twin settled" poll over DescribeTasks).

## Evidence
One replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 2377/3271 passed (72.7%), 699 mismatched, 195 errored, 0 skipped, 0 unloadable; bootstrap_signal false. The heading `### ec2__ecs__elbv2` reports 9/10 (90%) passing with exactly one failure — the one below — marked neither ALREADY FILED nor OWNED, so these services answer and this is a fidelity divergence, not a bootstrap gap.

[mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
  Error: the check timed out: its process outlived its 60s budget and was killed
  No assertion was reached and the report names no operation. Sequence the check replays: build an isolated estate (CreateVpc 10.0.0.0/16 with one /24 PRIVATE_ISOLATED subnet per zone, no IGW/NAT/endpoint), an ALB + target group, a Fargate cluster, task definitions pulling public.ecr.aws/docker/library/nginx:1.30, and a rolling service; carve a public subnet (CreateInternetGateway, AttachInternetGateway, CreateRouteTable, CreateRoute 0.0.0.0/0, CreateSubnet 10.0.9.0/24, AssociateRouteTable); RunTask the same definition into that public subnet with assignPublicIp ENABLED (the twin); UpdateService desiredCount 1 on the isolated service; then poll ListTasks(desiredStatus=STOPPED)+DescribeTasks up to 720 s at 15 s intervals while sampling DescribeTargetHealth, and poll DescribeTasks on the twin up to 300 s.
  Never reached, therefore unverified: task.stopCode == 'TaskFailedToStart'; task.stoppedReason starting with 'CannotPullContainerError'; DescribeServices reporting (desiredCount, runningCount) == (1, 0); no sampled TargetHealth.State equal to 'healthy'; and the twin's lastStatus == 'RUNNING'.
  Both polls wait only on emulator answers and each is far longer than the 60 s budget, so exhausting the budget means a task state the emulator never reaches rather than one slow response.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Create a VPC with one isolated /24 subnet per availability zone and NO internet gateway, NAT gateway or VPC endpoint; create an ALB and a target group in it, an ECS Fargate cluster, and a task definition whose container image is a public registry image (public.ecr.aws/docker/library/nginx:1.30); create a rolling service in the isolated subnets behind that target group with desiredCount 0.
3. Carve one public subnet in the same VPC: CreateInternetGateway + AttachInternetGateway, a route table with 0.0.0.0/0 to the gateway, a /24 subnet associated to it.
4. RunTask the same task definition into the public subnet with awsvpcConfiguration.assignPublicIp ENABLED, then UpdateService the isolated service to desiredCount 1.
5. Poll ListTasks(cluster, serviceName, desiredStatus=STOPPED) and DescribeTasks for the service's task, and DescribeTargetHealth on its target group.
   Expected (this recording): the task ends lastStatus STOPPED with stopCode 'TaskFailedToStart' and a stoppedReason starting 'CannotPullContainerError'; DescribeServices reports desiredCount 1 and runningCount 0; no target ever reports state 'healthy'.
6. Poll DescribeTasks on the public twin.
   Expected: lastStatus RUNNING.
   Observed: the check never reaches a verdict and is killed at the 60 s replay budget — one of the two task-state polls never satisfies its condition.
7. Re-run the check with per-call output to pin which poll stalls, fix the ECS task state machine's placement-time network evaluation behind it, then re-replay ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
