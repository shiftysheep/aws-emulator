Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f261d1455273d90c67d67c4e21ad2770cfbe7294

# ec2__ecs__elbv2: an ECS Fargate service scaled up into isolated (no-egress) subnets never reaches a terminal task state, so the stop-before-target-registration flow yields no verdict

> _Note: this issue was identified against the code base at commit `f261d1455273d90c67d67c4e21ad2770cfbe7294`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
ONE net-new root cause, reached through a single EC2 + ECS + ELBv2 flow. The failing check is marked neither "ALREADY FILED" nor "OWNED by" in the suite report, so no open issue carries its replay key.

Cause 1 of 1: scaling an ECS/Fargate service whose tasks are placed in isolated subnets (no internet gateway, no NAT, no interface endpoint) never settles — neither the task's terminal STOPPED outcome with its image-pull stopped reason, nor the target group's unchanged registration set, nor the egress-subnet twin's RUNNING state is ever observable.
Failing check: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

AWS:      recorded behavior only (the ECS Smithy model describes the shapes of Task.lastStatus / Task.stopCode / Task.stoppedReason but not the placement outcome, so the requirement here is the recorded flow). A Fargate task launched into subnets with no route to the internet and no registry interface endpoint cannot pull its container image: ECS retries the pull and then walks the task to lastStatus STOPPED with stopCode "TaskFailedToStart" and a stoppedReason whose fixed leading text is "CannotPullContainerError" followed by the variable pull diagnostic for the image named in the task definition. Because the task never reaches RUNNING, it is never registered into the service's target group, so DescribeTargetHealth never reports a target in state "healthy" for that group, and DescribeServices reports desiredCount/runningCount of the scaled value over 0. The same task definition launched into a subnet that does have egress reaches lastStatus RUNNING. Every stage is slow in absolute terms but every stage SETTLES, so a polling client gets a terminal answer on both arms of the differential.
Emulator: the flow produces no terminal value at all. The replay records "Error: the check timed out: its process outlived its 60s budget and was killed" — nothing was graded, because no poll of DescribeTasks/DescribeTargetHealth/DescribeServices ever satisfied its predicate. Against the emulator the isolated-subnet task never appears with desiredStatus STOPPED and lastStatus STOPPED, and the egress twin never appears as RUNNING, so both arms hang rather than answering.
Why:      this is precisely the differential a client uses to tell "my task cannot pull its image because its subnets have no egress" apart from "my task is running but unhealthy". A client polling DescribeTasks for stopCode/stoppedReason, or DescribeTargetHealth to confirm that no target registered, never terminates: a deployment tool waiting on a terminal task state blocks indefinitely instead of surfacing the pull failure, and nothing distinguishes a failed placement from a slow one.
Fix:      the ECS task-lifecycle path (task placement and its transition to STOPPED with stopCode/stoppedReason, reached from UpdateService/RunTask), its interaction with EC2 subnet routing (whether the chosen subnets have an egress path), and the ELBv2 target-registration path that must register a task only once it is RUNNING. A task that cannot start must reach STOPPED with its stopped reason, and a task that can must reach RUNNING and register — both promptly enough that the flow terminates.
Related open issues (same family and same scenario; none carries this check's replay key, which is why the report did not mark it OWNED, so this is filed as instructed and named here rather than suppressed): 20261219T002659Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service-b4519a.md, 20261219T102800Z-ec2-ecs-elbv2-scaling-an-isolated-ecs-service--r2.md, 20261219T103423Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service-08333e.md, 20261219T150317Z-ec2-ecs-elbv2-a-fargate-service-task-in.md, 20261219T224258Z-ec2-ecs-elbv2-a-fargate-service-task-in-ba999b.md and 20261220T002419Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-ecs.md.
Traces:   ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

## Evidence
Suite simparity-behavioral-aws-v1: 658/775 passed (84.9%). Service ec2__ecs__elbv2: 9/10 (90%), 1 failed — the only failing check in the whole report that the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
  Error: the check timed out: its process outlived its 60s budget and was killed

What the check was waiting on, from its own source in the report: after ecs.update_service(desiredCount=1) it polls elbv2.describe_target_health(TargetGroupArn=tg) and ecs.list_tasks(desiredStatus='STOPPED') + ecs.describe_tasks until a task with lastStatus == 'STOPPED' appears, then asserts task['stopCode'] == 'TaskFailedToStart' and task['stoppedReason'].startswith('CannotPullContainerError'), then asserts (desiredCount, runningCount) == (1, 0) and that no observed target health state was 'healthy'; finally it polls the egress-subnet twin until lastStatus is 'RUNNING'. Its sizing constants record the real timings: _PULL_FAILURE_DEADLINE_S = 720 ("measured ~300 s from RunTask to STOPPED in an isolated subnet") and _TWIN_DEADLINE_S = 300 ("The public twin reached RUNNING in ~30 s").

Expected (AWS): the isolated-subnet task becomes observable with desiredStatus/lastStatus STOPPED, stopCode 'TaskFailedToStart' and a stoppedReason beginning with the fixed text 'CannotPullContainerError' (the remainder being the registry/image diagnostic for the image in the task definition — a value, not part of the template); DescribeServices reports desiredCount 1 / runningCount 0; DescribeTargetHealth never reports 'healthy' for the service's target group; and the egress-subnet twin of the same task definition reaches lastStatus 'RUNNING'.
Actual (emulator): none of those become observable. No STOPPED task is ever listed for the service, no stopCode/stoppedReason is ever produced, the twin never reaches RUNNING, and the flow is killed with nothing graded.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/ecs/elbv2/iam clients at it.
1. ec2.create_vpc(CidrBlock='10.0.0.0/16') and two /24 subnets in two AZs with NO internet gateway, NO NAT and NO interface endpoint (isolated); plus a security group allowing TCP 80.
2. elbv2.create_load_balancer(Scheme='internal', Type='application') in those subnets, elbv2.create_target_group(Protocol='HTTP', Port=80, TargetType='ip', HealthCheckEnabled=True) and elbv2.create_listener forwarding to it.
3. ecs.create_cluster and ecs.register_task_definition for a Fargate awsvpc task (cpu 256 / memory 512) whose container image must be pulled from a public registry.
4. ecs.create_service(desiredCount=0, launchType='FARGATE', networkConfiguration.awsvpcConfiguration.subnets = the ISOLATED subnets, assignPublicIp='DISABLED', loadBalancers=[the target group]).
5. Separately ecs.run_task of the same task definition into a subnet that DOES have an internet gateway route and assignPublicIp='ENABLED' (the twin).
6. ecs.update_service(desiredCount=1) on the isolated service.
7. Poll ecs.list_tasks(desiredStatus='STOPPED') + ecs.describe_tasks for the new task's lastStatus/stopCode/stoppedReason, ecs.describe_services for desiredCount/runningCount, and elbv2.describe_target_health for the target group's states; poll ecs.describe_tasks for the twin's lastStatus.
Against the emulator step 7 never yields a terminal value on either arm and the session is exhausted.
Replay: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
