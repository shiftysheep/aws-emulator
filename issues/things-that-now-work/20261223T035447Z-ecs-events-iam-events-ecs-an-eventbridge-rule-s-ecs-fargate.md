Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 24af5a461932c8ea5269c68dc50c2f890291b1c3

# events/ecs: an EventBridge rule's ECS Fargate targets accept the event but never launch a task, so no ENI and no AssignPublicIp outcome is ever produced

> _Note: this issue was identified against the code base at commit `24af5a461932c8ea5269c68dc50c2f890291b1c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One root cause under the suite's `ecs__events__iam` heading.

Cause 1 of 1: an EventBridge rule with ECS targets accepts PutTargets and accepts the matching PutEvents, but the targets never produce a running task, so the AssignPublicIp setting is only echoed, never honored.
  AWS: recorded behavior only (no Smithy member states cross-service dispatch). An `events` rule whose target carries `EcsParameters` with `LaunchType=FARGATE` and `NetworkConfiguration.awsvpcConfiguration` reacts to a matching event by running the task definition on the named cluster under the target's RoleArn: the task becomes visible on the cluster (ListTasks/DescribeTasks) with an `elasticnetworkinterface` attachment, and the attached ENI gets a real, globally routable public IPv4 when `AssignPublicIp=ENABLED` and no public IP at all when an identical twin target in the same rule sets `AssignPublicIp=DISABLED`.
  Emulator: `PutTargets` accepts both targets (`FailedEntryCount == 0`) and `PutEvents` accepts the matching event (`FailedEntryCount == 0`), but no task from either target is ever observed on the cluster; the check keeps re-publishing the event and polling for a launched task until its process is killed at the suite's 60 s budget, so it never reaches the ENI/public-IP assertions. Hypothesis: the emulator stores and echoes an ECS target but performs no RunTask for it, so neither the task nor its ENI nor the public-IP outcome exists.
  Why: event-driven and scheduled Fargate work is wired exactly this way. A client gets a clean PutRule/PutTargets/PutEvents — every call reports success and the target reads back with the AssignPublicIp it set — and nothing runs; worse, the setting that decides whether the task can reach the internet is unverifiable, so a task that would have no egress on real AWS looks correctly configured here.
  Fix: the EventBridge target-dispatch path for `ecs` targets (translating a matched event into RunTask with the target's EcsParameters and RoleArn) together with the ECS task/ENI attachment state that RunTask must create, so DescribeTasks reports an elasticnetworkinterface attachment and the ENI reflects the requested AssignPublicIp.
  Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip

## Evidence
ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
  accepted: PutTargets with two ECS targets on one rule (AssignPublicIp ENABLED and DISABLED) -> FailedEntryCount 0; PutEvents of the matching event -> FailedEntryCount 0.
  expected: within the launch deadline, one task per target is visible on the cluster; the ENABLED target's task ENI carries a globally routable public IPv4 and the DISABLED twin's ENI carries none.
  actual:   no task from either target is ever observed; the check polls (re-publishing the event every 30 s) and is killed — 'the check timed out: its process outlived its 60s budget and was killed' — before reaching the ENI assertions.
  Note: this is a timeout, not an asserted value. A correctly dispatching emulator launches the tasks promptly and the poll loop exits at once, so the timeout is evidence the dispatch does not happen; the exact point of failure after task launch is not observable from this replay.

## Steps to Reproduce
1. Create an ECS cluster, a task role trusting ecs-tasks.amazonaws.com, an EventBridge role allowed to ecs:RunTask and iam:PassRole that task role, and register a Fargate (awsvpc) task definition.
2. PutRule with EventPattern {"source": ["<token>"]}.
3. PutTargets with two ECS targets of that one rule, identical except AssignPublicIp: one ENABLED, one DISABLED, each with LaunchType FARGATE and awsvpcConfiguration naming the subnets/security group.
4. PutEvents with Source=<token>.
5. Poll the cluster for tasks started by each target: no task ever appears. On AWS one task per target appears; DescribeTasks then exposes each task's ENI, and DescribeNetworkInterfaces shows a public IPv4 only for the ENABLED target.
