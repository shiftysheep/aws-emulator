Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1da7ded5bd8f2aefe30672d79e959a370caedbae

# ecs__events__iam: an EventBridge rule's Fargate ECS targets accept PutTargets and PutEvents but launch no task, so AssignPublicIp never governs the task ENI's public IP

> _Note: this issue was identified against the code base at commit `1da7ded5bd8f2aefe30672d79e959a370caedbae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: a rule with two Fargate ECS targets on one cluster — identical except that one sets EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp=ENABLED and its twin DISABLED — accepts both targets and every matching event, yet no ECS task is ever launched for either target, so the public-IP outcome the target configuration governs is never produced.

AWS: Smithy (com.amazonaws.eventbridge) models Target.EcsParameters with TaskDefinitionArn required (@length 1..1600), LaunchType (enum, 'the launch type that you specify here must match one of the launch type (compatibilities) of the target task'), and NetworkConfiguration documented as 'required if LaunchType is FARGATE because the awsvpc mode is required for Fargate tasks'; AwsVpcConfiguration requires Subnets and documents AssignPublicIp as "Specifies whether the task's elastic network interface receives a public IP address. You can specify ENABLED only when LaunchType in EcsParameters is set to FARGATE." Recorded behavior: on a matching event EventBridge performs ecs:RunTask under the target's RoleArn; the launched task is returned by ecs:ListTasks for that cluster and ecs:DescribeTasks shows it carrying the target Input's containerOverrides and an attachments[] entry of type ElasticNetworkInterface that settles at status ATTACHED with a details entry networkInterfaceId=eni-<id>. ec2:DescribeNetworkInterfaces for the ENABLED target's ENI then reports Association.PublicIp as a globally routable address, and for the DISABLED twin reports no Association.PublicIp. Reference: https://docs.aws.amazon.com/AmazonECS/latest/developerguide/task-networking-awsvpc.html

Emulator: PutTargets answers FailedEntryCount=0 for both ECS targets and every PutEvents answers FailedEntryCount=0, but no task carrying either target's container-override marker ever appears in ListTasks(desiredStatus=RUNNING) or ListTasks(desiredStatus=STOPPED) for the cluster. The check re-publishes a matching event and polls for the launched tasks; nothing is ever observed and the process is killed at the suite budget ('the check timed out: its process outlived its 60s budget and was killed'), so the ENABLED-vs-DISABLED public-IP assertion is never reached. The dispatch fails silently: no FailedEntries entry, no error code, no task, and therefore no ENI and no Association.PublicIp to compare.

Why: a client that wires a rule to a Fargate ECS target sees success-shaped PutTargets and PutEvents responses and then gets nothing — no task, no ENI, no public IP. Event-driven 'rule fires -> RunTask' workloads look healthy on the control plane while never running, and because the silence is indistinguishable from a slow launch there is no error for the caller to react to. Any code that depends on AssignPublicIp (egress to the internet from a public subnet, or the guarantee that a DISABLED task has no public address) cannot be exercised at all.

Fix: the EventBridge event-dispatch path for ECS targets — the component that, on a rule match, turns a target's EcsParameters (TaskDefinitionArn, LaunchType=FARGATE, PlatformVersion, NetworkConfiguration.awsvpcConfiguration Subnets/SecurityGroups/AssignPublicIp) and Input containerOverrides into an ecs:RunTask on the target cluster under its RoleArn — plus the ECS task state that must expose the launched task through ListTasks/DescribeTasks with an ElasticNetworkInterface attachment reaching ATTACHED, and the EC2 network-interface state that must set or omit Association.PublicIp according to AssignPublicIp.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip. The suite did not mark this failure as owned or already filed, so it is reported here; these open issues describe the same area but none carries this check's replay key: 20261224T140509Z-ecs-events-iam-an-eventbridge-rule-s-fargate--r3.md, 20261223T165457Z-ecs-events-iam-an-eventbridge-rule-s-fargate-fe3776.md and 20261223T035447Z-ecs-events-iam-events-ecs-an-eventbridge-rule-s-ecs-fargate.md.

## Evidence
Expected (AWS): after PutTargets returns FailedEntryCount=0 for two FARGATE ECS targets on one rule and a matching PutEvents returns FailedEntryCount=0, ecs:ListTasks(cluster, desiredStatus=RUNNING|STOPPED) returns one task per target; ecs:DescribeTasks shows each task's overrides.containerOverrides[].environment carrying that target's marker and an attachments[] entry of type ElasticNetworkInterface reaching status ATTACHED with details networkInterfaceId=eni-<id>; ec2:DescribeNetworkInterfaces reports Association.PublicIp as a globally routable address for the AssignPublicIp=ENABLED target's ENI and no Association.PublicIp for the DISABLED twin's ENI.

Actual (emulator): PutTargets -> FailedEntryCount=0; repeated PutEvents -> FailedEntryCount=0; no task carrying either marker ever appears in ListTasks/DescribeTasks for the cluster over the whole poll window, so no ENI attachment and no public-IP comparison exist. Suite report: [mismatch] ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip — 'Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create an ECS cluster, a task role trusting ecs-tasks.amazonaws.com, and an EventBridge role trusting events.amazonaws.com with ecs:RunTask on * and iam:PassRole on the task role.
2. RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512 and one essential container.
3. PutRule with EventPattern {"source": ["<token>"]}; PutTargets with two targets, both Arn=<clusterArn> and RoleArn=<events role>, EcsParameters={TaskDefinitionArn, LaunchType: FARGATE, PlatformVersion: LATEST, NetworkConfiguration.awsvpcConfiguration={Subnets, SecurityGroups, AssignPublicIp: ENABLED}} for the first and AssignPublicIp: DISABLED for the second, each with an Input setting a distinguishing containerOverrides environment marker. Assert FailedEntryCount == 0.
4. PutEvents Entries=[{Source: <token>, DetailType: 'deploy', Detail: '{}'}]; assert FailedEntryCount == 0, re-publishing periodically.
5. Poll ecs:ListTasks(cluster, desiredStatus=RUNNING) and (desiredStatus=STOPPED) and DescribeTasks the returned ARNs for the override marker. Observed: no task for either target, ever.
6. The remaining steps are therefore unreachable: await each task's ElasticNetworkInterface attachment (status ATTACHED with networkInterfaceId) and compare ec2:DescribeNetworkInterfaces Association.PublicIp between the ENABLED task (a globally routable IP) and the DISABLED twin (none).
