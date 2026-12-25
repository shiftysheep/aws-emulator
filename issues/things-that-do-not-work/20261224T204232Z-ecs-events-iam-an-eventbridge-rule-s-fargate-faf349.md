Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ecs__events__iam: an EventBridge rule's Fargate ECS targets accept PutTargets/PutEvents but launch no observable task, so AssignPublicIp never governs a task ENI

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: two ECS Fargate targets on one rule (AssignPublicIp ENABLED and DISABLED) are accepted, the matching events are accepted, but no task is ever launched for either target, so the public-IP differential is unobservable.

AWS: recorded behavior only for the launch itself (the EventBridge model types Target.EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp as an enum but says nothing about the resulting ENI). Against real AWS, PutTargets returns FailedEntryCount 0, each matching PutEvents returns FailedEntryCount 0, and within the launch window each target produces one ECS task (findable by its marker) whose awsvpc ENI then carries a globally routable public IPv4 address when AssignPublicIp is ENABLED and no public IP at all on the identical twin target with AssignPublicIp DISABLED.

Emulator: PutTargets and PutEvents are accepted, but the loop that republishes the event every 30s and lists the launched tasks never sees a task for either the "public" or the "private" target; the check is killed at the suite's 60s process budget ("the check timed out: its process outlived its 60s budget and was killed") before any ENI or public IP can be read. AssignPublicIp is therefore only an echoed configuration value — it never reaches a task ENI, because no task exists.

Why: a client that schedules ECS work from EventBridge sees a successful PutTargets/PutEvents and no work: nothing runs, nothing is logged, nothing is reachable on a public address, and there is no failed-entry or dead-letter record to explain the loss.

Fix: the EventBridge rule-dispatch path for ECS targets — it must actually invoke ECS RunTask with the target's EcsParameters (task definition, launch type, network configuration, tags) and let the resulting task attach an ENI that honours AssignPublicIp.

Related but not covering: 20261224T165702Z-ecs-events-iam-an-eventbridge-ecs-target-s--r2.md, 20261224T160323Z-ecs-events-iam-an-eventbridge-rule-s-fargate-0c8824.md and 20261224T140509Z-ecs-events-iam-an-eventbridge-rule-s-fargate--r3.md describe this surface, but none carries this check's replay key, so this failure is filed rather than assumed covered.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Suite report, ### ecs__events__iam:
  [mismatch] ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: one launched task per target; the ENABLED target's task ENI carries a global public IPv4 address, the DISABLED twin's ENI carries none.
Actual: PutTargets returns FailedEntryCount 0 and PutEvents returns FailedEntryCount 0, but no task is ever listed for either marker, so no ENI and no public-IP outcome is produced; the check is killed while still republishing and polling.

## Steps to Reproduce
1. Create an ECS cluster, a task role trusting ecs-tasks.amazonaws.com, an EventBridge invocation role, and register an awsvpc/FARGATE task definition.
2. PutRule with EventPattern {"source": ["<token>"]}.
3. PutTargets with two ECS targets on that rule — identical except AssignPublicIp ENABLED on one and DISABLED on the other, each tagged with its own marker.
4. PutEvents an event matching the pattern (repeat every 30s).
5. List tasks on the cluster by marker: no task appears for either target, so DescribeTasks/DescribeNetworkInterfaces never yields an ENI to test for a public IP.
