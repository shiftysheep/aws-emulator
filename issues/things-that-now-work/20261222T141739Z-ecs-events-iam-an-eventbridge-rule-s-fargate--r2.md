Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18

# ecs__events__iam: an EventBridge rule's Fargate ECS target launches no observable task, so AssignPublicIp never governs the launched task's ENI public IP

> _Note: this issue was identified against the code base at commit `d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose targets are ECS tasks (EcsParameters, Fargate, awsvpcConfiguration) accepts PutTargets and PutEvents but never launches a task that ECS can be seen to own, so the AssignPublicIp differential between two otherwise identical twin targets is unobservable.

AWS: recorded behavior only for the end-to-end launch (the Smithy model only shapes the request: Target.EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp is the enum AssignPublicIp with values ENABLED | DISABLED). PutTargets with two ECS targets on one rule returns FailedEntryCount 0, and PutEvents matching the rule's pattern returns FailedEntryCount 0 and causes EventBridge to call ECS RunTask once per target with the target's role. Each launched task becomes listable/describable under the named cluster with its startedBy/group traceable to the rule target, its ENI attachment settles, and — per the awsvpc task-networking rules — the ENI of the task launched by the AssignPublicIp=ENABLED target is given a real, globally-routable public IP, while the identical twin target with AssignPublicIp=DISABLED produces a task whose ENI has no public IP (DescribeNetworkInterfaces reports no Association.PublicIp).

Emulator: after the rule and both targets are accepted and the event is republished every 30s for up to 420s, no task from either target is ever found by the check's ECS lookup, so it never reaches the ENI/public-IP comparison; the run is killed with `the check timed out: its process outlived its 60s budget and was killed`. The emulator is what is being polled throughout (EventBridge PutEvents, ECS list/describe tasks, EC2 DescribeNetworkInterfaces), so the non-convergence is the emulator's.

Why: a client that uses EventBridge to run ECS tasks (the standard scheduled/event-driven task pattern) sees its rule and targets accepted and its events accepted, yet no task ever runs. Nothing surfaces the failure — there is no task, no failure entry and no dead letter — and the AssignPublicIp setting, which decides whether the task can reach the internet at all, is never applied to anything.

Fix: the EventBridge rule-target dispatch path for ECS targets and the ECS RunTask-from-target state it feeds — a matched event must invoke RunTask per ECS target with that target's EcsParameters/NetworkConfiguration, the resulting task must be visible under its cluster, and its ENI must be given a public IP exactly when the target's awsvpcConfiguration.AssignPublicIp is ENABLED.

Related (not covering this cause): open issues 20261217T071158Z-ecs-events-iam-an-eventbridge-rule-s-ecs.md, 20261218T162721Z-ecs-events-iam-an-eventbridge-rule-s-fargate-e3ef21.md and 20261217T010516Z-ecs-events-iam-an-eventbridge-launched-ecs-task-never-reaches-a.md describe the same estate, and the ecs__events__logs issues (e.g. 20261220T174630Z) describe the PassRole sibling. None carried this check's replay key, so it is filed here with that key.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Check: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Verdict: mismatch
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
  - PutTargets(Rule, [ECS target 'public' AssignPublicIp=ENABLED, ECS target 'private' AssignPublicIp=DISABLED]) -> FailedEntryCount 0
  - PutEvents(Source=<rule source>) -> FailedEntryCount 0, and ONE ECS task launched per target, findable under the cluster
  - task from the ENABLED target: its ENI has a real public IP (ipaddress.ip_address(ip).is_global is true)
  - task from the DISABLED target: its ENI has no public IP (None)

Actual (emulator): after repeated PutEvents over the launch deadline the set of launched tasks stays empty for BOTH targets ({'public','private'} never becomes a subset of the observed launches), so neither ENI nor public IP is ever reached and the run is killed at its budget. No failure entry and no dead letter is produced to explain the absent launch.

## Steps to Reproduce
1. CreateCluster, create an ecs-tasks.amazonaws.com task role and an events.amazonaws.com role permitted to ecs:RunTask and iam:PassRole on it, and RegisterTaskDefinition for a Fargate awsvpc task.
2. PutRule with EventPattern {"source": ["<tok>"]}.
3. PutTargets on that rule with two ECS targets that differ ONLY in EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp: one ENABLED, one DISABLED (same cluster, same task definition, same role, distinguishable markers).
4. PutEvents(Entries=[{Source: '<tok>', DetailType: 'deploy', Detail: '{}'}]) and republish every 30s.
5. Poll ECS for tasks launched under the cluster attributable to each target.
6. Observe that no task is launched for either target; AWS launches one per target, and DescribeNetworkInterfaces on their ENIs shows a global public IP for the ENABLED target and none for the DISABLED twin.
