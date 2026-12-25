Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: ea1a63388f2a191f50a43fe2477aea020a90f590

# ecs__events__iam: an EventBridge rule's Fargate ECS targets accept PutTargets/PutEvents but launch no task, so AssignPublicIp never governs the task ENI's public IP

> _Note: this issue was identified against the code base at commit `ea1a63388f2a191f50a43fe2477aea020a90f590`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: a rule whose two targets are Fargate ECS tasks on the same cluster — one with EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp=ENABLED, its otherwise identical twin with DISABLED — accepts the targets and every published event, yet no task is ever launched, so the AssignPublicIp outcome is never produced.

AWS: Smithy (com.amazonaws.eventbridge) models Target.EcsParameters with TaskDefinitionArn required and NetworkConfiguration documented as required when LaunchType is FARGATE ('the awsvpc mode is required for Fargate tasks'); AwsVpcConfiguration.AssignPublicIp is documented as 'Specifies whether the task's elastic network interface receives a public IP address. You can specify ENABLED only when LaunchType in EcsParameters is set to FARGATE.' Recorded behavior: on a matching event EventBridge calls ecs:RunTask under the target's RoleArn; the launched task appears in ecs:ListTasks/DescribeTasks for the target cluster carrying the target Input's containerOverrides, and acquires an attachment of type ElasticNetworkInterface that settles at status ATTACHED with a networkInterfaceId detail. ec2:DescribeNetworkInterfaces for the ENABLED target's ENI then reports an Association.PublicIp that is a globally routable address, and for the DISABLED twin's ENI reports no public IP. Reference: https://docs.aws.amazon.com/AmazonECS/latest/developerguide/task-networking-awsvpc.html

Emulator: PutTargets answers FailedEntryCount=0 for both ECS targets and PutEvents answers FailedEntryCount=0 for every event, but no task carrying the target's container override ever appears for either target. The check republishes a matching event every 30s and polls ListTasks for up to 420s; it observes nothing and is killed at the suite's 60s budget ('the check timed out: its process outlived its 60s budget and was killed'), so the assertion it would have reached ({'public','private'} <= launched) never runs. The delivery is dropped silently: no failed entry, no error code, no task — and with no task there is no ENI attachment, so the ENABLED-vs-DISABLED public-IP comparison is unreachable.

Why: a client that wires a rule to a Fargate ECS target gets success-shaped PutTargets and PutEvents responses and then nothing at all — no task, no ENI, no public IP. Event-driven batch/cron workloads built on 'rule fires -> RunTask' look healthy on the control plane while never running, and because the absence is indistinguishable from a slow launch the caller has no error to act on.

Fix: the EventBridge event-dispatch path for ECS targets — the component that, on a rule match, turns a target's EcsParameters (TaskDefinitionArn, LaunchType=FARGATE, PlatformVersion, NetworkConfiguration.awsvpcConfiguration with Subnets/SecurityGroups/AssignPublicIp) and Input containerOverrides into an ecs:RunTask on the target cluster under its RoleArn — together with the ECS task state that must expose the launched task through ListTasks/DescribeTasks with an ElasticNetworkInterface attachment reaching ATTACHED, and the EC2 network-interface state that must set or omit Association.PublicIp according to AssignPublicIp.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip. Open issues describe this same area but none carries this check's replay key, so the suite did not mark the failure as owned: 20261223T165457Z-ecs-events-iam-an-eventbridge-rule-s-fargate-fe3776.md, 20261223T035447Z-ecs-events-iam-events-ecs-an-eventbridge-rule-s-ecs-fargate.md, 20261223T002345Z-ecs-events-logs-an-eventbridge-rule-s-ecs--r2.md and 20261223T181125Z-ecs-events-logs-an-eventbridge-rule-s-ecs-a74f5f.md.

## Evidence
Expected (AWS): after PutTargets(FailedEntryCount=0) on a rule with two FARGATE ECS targets and a matching PutEvents, ListTasks(cluster, desiredStatus=RUNNING|STOPPED) returns one task per target; DescribeTasks shows each task's overrides.containerOverrides[].environment carrying the target's marker (public / private) and an attachments[] entry of type ElasticNetworkInterface reaching status ATTACHED with a details entry networkInterfaceId=eni-<id>; DescribeNetworkInterfaces reports Association.PublicIp as a globally routable address for the ENABLED target's ENI and no public IP for the DISABLED twin's ENI.

Actual (emulator): PutTargets -> FailedEntryCount=0; repeated PutEvents -> FailedEntryCount=0; no task carrying either marker ever appears over the whole poll window. Suite report: [mismatch] ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip — 'Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create an ECS cluster, a task role trusting ecs-tasks.amazonaws.com, and an EventBridge role trusting events.amazonaws.com allowed ecs:RunTask and iam:PassRole on the task role.
2. RegisterTaskDefinition with networkMode=awsvpc and requiresCompatibilities=[FARGATE].
3. PutRule with EventPattern {"source": ["<token>"]}, then PutTargets with two targets, both Arn=<clusterArn>, RoleArn=<events role>, EcsParameters={TaskDefinitionArn, LaunchType: FARGATE, PlatformVersion: LATEST, NetworkConfiguration.awsvpcConfiguration={Subnets, SecurityGroups, AssignPublicIp: ENABLED}} for the first and AssignPublicIp: DISABLED for the second, each Input setting a distinguishing container-override env var. Assert FailedEntryCount == 0.
4. PutEvents with Entries=[{Source: <token>, DetailType: 'deploy', Detail: '{}'}]; assert FailedEntryCount == 0. Re-publish every 30s.
5. Poll ecs:ListTasks(cluster, desiredStatus=RUNNING) and (desiredStatus=STOPPED) and DescribeTasks the returned ARNs for the override marker. Observed: no task for either target, ever.
6. The follow-on steps are therefore never reached: await each task's ElasticNetworkInterface attachment (ATTACHED + networkInterfaceId) and compare ec2:DescribeNetworkInterfaces Association.PublicIp between the ENABLED task (a globally routable IP) and the DISABLED twin (none).
