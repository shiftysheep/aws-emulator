Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 8839986f7cc654e8c1af6907ebaaad6ef757bb9b

# ec2__ecs__elbv2: scaling the isolated-subnet ECS service up reaches no verdict — the task-stops-before-any-target-registers flow is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `8839986f7cc654e8c1af6907ebaaad6ef757bb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
ONE net-new root cause reached through one EC2+ECS+ELBv2 flow. The failing check is marked neither "ALREADY FILED" nor "OWNED by" in the suite report, so no open issue carries its replay key.

Cause 1 of 1: the whole scale-up flow for an ECS service whose tasks run in isolated (no-egress) subnets never settles inside a client's session, so neither the task's STOPPED outcome nor the state of the target group is ever observed.
Failing check: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

AWS:      recorded behavior only. A Fargate task placed in subnets with no route to the internet and no interface endpoints for the registry cannot pull its image: the task walks to lastStatus STOPPED with a stopped reason naming the pull failure (TaskFailedToStart / CannotPullContainerError), and because it never reaches RUNNING it is never registered as a target, so the service's target group keeps its pre-scale registration set and the ALB never routes to the new task. The public twin of the same service — identical task definition in subnets that do have egress — reaches RUNNING and registers. Each stage is slow in absolute terms (the check sizes the pull-failure tail at ~720 s and the twin at ~300 s) but each stage SETTLES, so a polling client gets a terminal answer for both arms of the differential.
Emulator: the check is killed outright — "Error: the check timed out: its process outlived its 60s budget and was killed" — with nothing graded. The replay does not name which call held the budget; what it establishes is that this flow reaches no terminal state against the emulator.
Why:      this is the differential a client depends on to tell "my task cannot pull its image because its subnets have no egress" apart from "my task is unhealthy". Against the emulator neither arm produces an observable outcome: the isolated task never reports a STOPPED status with a pull-failure reason, the target group's registration set is never observable as unchanged, and the public twin's RUNNING/registered state is never reached either. A client polling DescribeTasks or DescribeTargetHealth for a terminal answer hangs.
Fix:      the ECS task-lifecycle and ELBv2 target-registration paths these services serve — a task that cannot start must reach STOPPED with its stopped reason, and a task that can must reach RUNNING and register, both promptly enough that the flow terminates rather than consuming a client's whole session.
Related open issues (same family and same scenario; none carries this check's replay key, which is why the report did not mark it OWNED): 20261218T111255Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service.md, 20261219T002659Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service-b4519a.md, 20261219T102800Z-ec2-ecs-elbv2-scaling-an-isolated-ecs-service--r2.md, 20261219T103423Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service-08333e.md, 20261219T150317Z-ec2-ecs-elbv2-a-fargate-service-task-in.md and 20261219T224258Z-ec2-ecs-elbv2-a-fargate-service-task-in-ba999b.md.
Traces:   ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

## Evidence
Suite simparity-behavioral-aws-v1: 2234/3271 passed (68.3%); service ec2__ecs__elbv2 9/10 with 1 failure, which the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
  Error: the check timed out: its process outlived its 60s budget and was killed

The check's own budgets show what it was waiting for: _PULL_FAILURE_DEADLINE_S = 720 ("Fargate retries the image pull before giving up; measured ~300 s from RunTask to STOPPED in an isolated subnet"), _TWIN_DEADLINE_S = 300 ("The public twin reached RUNNING in ~30 s") and _TEARDOWN_DEADLINE_S = 480 (ALB ENIs before subnets/groups, DRAINING services before the cluster).

Expected (AWS): the isolated-subnet task reaches lastStatus STOPPED with a stopped reason naming the image-pull failure (TaskFailedToStart / CannotPullContainerError) and is never registered in the service's target group, while the public twin reaches RUNNING and registers.
Actual (emulator): nothing is observed — the flow produces no terminal task status and no target-health transition before the client's session ends.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/ecs/elbv2 clients at it.
1. ec2.create_vpc plus two subnets WITHOUT any route to an internet gateway or NAT (isolated) and two subnets WITH egress, and a security group.
2. elbv2.create_load_balancer + create_target_group(TargetType='ip') + create_listener wired to it.
3. ecs.create_cluster and ecs.register_task_definition for a Fargate task whose image must be pulled from a registry.
4. ecs.create_service with networkConfiguration.awsvpcConfiguration.subnets = the ISOLATED subnets and the target group attached; then ecs.update_service(desiredCount=<n+1>) to scale up.
5. Poll ecs.describe_tasks for the new task's lastStatus and stoppedReason, and elbv2.describe_target_health for the target group's registration set.
6. Repeat 4-5 with the egress subnets as the public twin.
Against the emulator the client's 60 s session is exhausted before step 5 yields any terminal value.
Replay ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
