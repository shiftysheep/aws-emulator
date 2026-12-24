Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 396c96947aa3576486f255fcb90199ecd105118a

# ecs__events__iam: an EventBridge rule's Fargate ECS targets accept the event but launch no observable task, so AssignPublicIp never governs the task's ENI public IP

> _Note: this issue was identified against the code base at commit `396c96947aa3576486f255fcb90199ecd105118a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: an EventBridge rule whose targets are two Fargate ECS tasks on the same cluster (one with EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp=ENABLED, its identical twin with DISABLED) accepts PutTargets and PutEvents, but no task is ever launched on the cluster, so the AssignPublicIp outcome is never observable. Failing check: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

AWS: Smithy (com.amazonaws.eventbridge) models EcsParameters with required TaskDefinitionArn, LaunchType (enum, FARGATE), and NetworkConfiguration, documented as "required if LaunchType is FARGATE because the awsvpc mode is required for Fargate tasks"; AwsVpcConfiguration.AssignPublicIp is documented as "Specifies whether the task's elastic network interface receives a public IP address. You can specify ENABLED only when LaunchType in EcsParameters is set to FARGATE." On AWS, a matching event delivered to such a target causes EventBridge to call ecs:RunTask under the target's RoleArn; the resulting task appears in ListTasks/DescribeTasks for the cluster, carries the Input containerOverrides it was launched with, and acquires an attachment of type ElasticNetworkInterface that settles at status ATTACHED with a networkInterfaceId detail. EC2's DescribeNetworkInterfaces for that ENI then reports Association.PublicIp set to a globally routable address when AssignPublicIp=ENABLED, and reports no Association.PublicIp when it is DISABLED. Reference: https://docs.aws.amazon.com/AmazonECS/latest/developerguide/task-networking-awsvpc.html

Emulator: PutTargets returns FailedEntryCount=0 for both ECS targets and PutEvents returns FailedEntryCount=0 for every published event, but ECS ListTasks (desiredStatus RUNNING and STOPPED) on the target cluster never returns any task carrying the SIM2REAL_TARGET container override, for either the ENABLED or the DISABLED target. The check republishes a matching event every 30s and polls for up to 420s; it never observes a single launched task and is killed at the suite's 60s budget with "the check timed out: its process outlived its 60s budget and was killed". Because nothing is ever launched, no ENI attachment is produced, so the downstream DescribeNetworkInterfaces Association.PublicIp comparison between the ENABLED and DISABLED twins is never reached. The delivery is silently dropped: there is no failed entry, no error code and no task.

Why: a client that wires an EventBridge rule to a Fargate ECS target gets a success-shaped PutTargets/PutEvents pair and then nothing at all — no task, no ENI, no public IP. Event-driven batch/cron workloads built on "rule fires -> RunTask" appear healthy on the control plane while never running, and any test that asserts a Fargate task's public-IP reachability (AssignPublicIp ENABLED vs DISABLED) can never reach a verdict. The absence is indistinguishable from a slow launch, so callers have no error to act on.

Fix: the EventBridge event-dispatch path for ECS targets — the component that, on a rule match, translates a target's EcsParameters (TaskDefinitionArn, LaunchType=FARGATE, PlatformVersion, NetworkConfiguration.awsvpcConfiguration with Subnets/SecurityGroups/AssignPublicIp, and the target Input containerOverrides) into an ecs:RunTask against the target's cluster ARN under its RoleArn — plus the ECS task state that must then expose the launched task through ListTasks/DescribeTasks with an ElasticNetworkInterface attachment reaching ATTACHED and a networkInterfaceId, and the EC2 network-interface state that must set or omit Association.PublicIp according to AssignPublicIp.

Related open issues describe the same area but none carries this check's replay key, so the suite did not mark this failure as owned: 20261217T071158Z-ecs-events-iam-an-eventbridge-rule-s-ecs.md, 20261218T162721Z-ecs-events-iam-an-eventbridge-rule-s-fargate-e3ef21.md, 20261222T141739Z-ecs-events-iam-an-eventbridge-rule-s-fargate--r2.md and 20261223T035447Z-ecs-events-iam-events-ecs-an-eventbridge-rule-s-ecs-fargate.md.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip (the only failing check in this suite run not already owned or already filed).

## Evidence
Expected (AWS): after PutTargets(FailedEntryCount=0) on a rule with two FARGATE ECS targets and a matching PutEvents, ListTasks(cluster, desiredStatus=RUNNING|STOPPED) returns a task per target; DescribeTasks shows each task's overrides.containerOverrides[].environment containing SIM2REAL_TARGET=public / SIM2REAL_TARGET=private, and an attachments[] entry of type ElasticNetworkInterface with status ATTACHED and a details entry networkInterfaceId=eni-<id>. DescribeNetworkInterfaces for the ENABLED target's ENI reports Association.PublicIp set to a globally routable address; for the DISABLED twin's ENI, Association is absent/has no PublicIp.

Actual (emulator): PutTargets -> FailedEntryCount=0; repeated PutEvents -> FailedEntryCount=0; ListTasks for the cluster returns no task carrying the SIM2REAL_TARGET override for either target over the entire 420s poll window. The assertion that would have been reached is `assert {"public", "private"} <= set(launched)` ("after N event(s) in 420s the targets launched [], expected one task per target"); instead the process is killed first and the suite reports: `[mismatch] ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip — Error: the check timed out: its process outlived its 60s budget and was killed`. No error code, no FailedEntries and no task: the ECS target delivery is dropped silently.

## Steps to Reproduce
1. Create an ECS cluster, a task role trusting ecs-tasks.amazonaws.com, and an EventBridge role trusting events.amazonaws.com with an inline policy allowing ecs:RunTask on * and iam:PassRole on the task role.
2. RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512, runtimePlatform={cpuArchitecture: ARM64, operatingSystemFamily: LINUX} and one container named CodeTestContainer.
3. PutRule with EventPattern {"source": ["<tok>"]}, then PutTargets with two targets on that rule, both Arn=<clusterArn>, RoleArn=<eventbridge role>, EcsParameters={TaskDefinitionArn, LaunchType: FARGATE, PlatformVersion: LATEST, NetworkConfiguration.awsvpcConfiguration={Subnets:[<subnet>], SecurityGroups:[<sg>], AssignPublicIp: ENABLED}} for the first and AssignPublicIp: DISABLED for the second, each with Input setting container override env SIM2REAL_TARGET=public / =private. Assert FailedEntryCount == 0.
4. PutEvents with Entries=[{Source: <tok>, DetailType: "deploy", Detail: "{}"}]; assert FailedEntryCount == 0.
5. Poll ecs:ListTasks(cluster, desiredStatus=RUNNING) and (desiredStatus=STOPPED) and DescribeTasks the returned ARNs, looking for tasks whose overrides carry SIM2REAL_TARGET. Observed: no task ever appears for either target (re-publishing the event every 30s for 420s does not change this).
6. Consequently the follow-on steps never run: waiting for each task's ElasticNetworkInterface attachment to reach ATTACHED, reading its networkInterfaceId, and comparing ec2:DescribeNetworkInterfaces Association.PublicIp between the ENABLED task (expected: a globally routable public IP) and the DISABLED twin (expected: none).
