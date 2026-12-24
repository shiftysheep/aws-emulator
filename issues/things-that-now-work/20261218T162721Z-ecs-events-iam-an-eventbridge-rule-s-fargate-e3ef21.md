Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: abda7a411b29ba86415803bad4eb694822a77f88

# ecs__events__iam: an EventBridge rule's Fargate ECS target launches no task, so AssignPublicIp never governs the launched task's ENI public IP

> _Note: this issue was identified against the code base at commit `abda7a411b29ba86415803bad4eb694822a77f88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an EventBridge rule whose targets are ECS Fargate tasks never produces a task that ECS reports, so the target's EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp is never applied to a real elastic network interface. Failing check: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

AWS: PutTargets accepts an ECS cluster ARN target with EcsParameters (LaunchType FARGATE, TaskDefinitionArn, NetworkConfiguration.awsvpcConfiguration with Subnets/SecurityGroups/AssignPublicIp) and a RoleArn carrying ecs:RunTask plus iam:PassRole on the task role. Each matching PutEvents entry makes EventBridge call ecs:RunTask on that cluster once. The launched task is then observable: ecs:ListTasks (desiredStatus RUNNING, then STOPPED) returns its taskArn, ecs:DescribeTasks returns it with the target's Input containerOverrides echoed under overrides.containerOverrides, and with an Attachment of type 'ElasticNetworkInterface' whose status walks to 'ATTACHED' and whose details carry networkInterfaceId (Smithy: com.amazonaws.ecs#Attachment — type is 'such as ElasticNetworkInterface'; status valid values PRECREATED, CREATED, ATTACHING, ATTACHED, DETACHING, DETACHED, DELETED, FAILED; details 'For elastic network interfaces, this includes the network interface ID, the MAC address, the subnet ID, and the private IPv4 address'). AssignPublicIp is not an echoed field: Smithy com.amazonaws.ecs#AwsVpcConfiguration.assignPublicIp is documented as 'Whether the task's elastic network interface receives a public IP address', so with ENABLED ec2:DescribeNetworkInterfaces on that eni-... must report Association.PublicIp set to a globally routable address, and with DISABLED on an otherwise identical twin target in the same rule it must report no Association.PublicIp at all. Reference: https://docs.aws.amazon.com/AmazonECS/latest/developerguide/task-networking-awsvpc.html

Emulator: the check creates the cluster, task role, EventBridge role (ecs:RunTask on *, iam:PassRole on the task role), the FARGATE/awsvpc task definition, a rule on the default bus, and two targets differing only in AssignPublicIp (ENABLED marker 'public', DISABLED marker 'private'). PutTargets returns FailedEntryCount 0 and every PutEvents returns FailedEntryCount 0, so nothing is refused on the wire. But the poll loop over ecs:ListTasks/ecs:DescribeTasks never observes a task carrying either SIM2REAL_TARGET override marker, so the loop re-publishes and re-polls until the harness kills the process: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No task, hence no ENI attachment, hence no public-IP verdict for either target — against a correct emulator the first poll would already see both tasks and the whole check would finish in seconds.

Why: a client that wires an EventBridge rule to an ECS Fargate target sees a fully successful control plane — the rule, the targets and every PutEvents are accepted — and no workload ever runs. Scheduled/event-driven batch jobs silently never execute, ListTasks/DescribeTasks report nothing, and the AssignPublicIp network contract (the difference between a task that can reach the internet and one that cannot) is unobservable, so IaC and runtime network-reachability behavior cannot be validated at all.

Fix: the EventBridge target-delivery path for ECS targets — the events rule dispatcher must invoke the ECS RunTask path for a cluster-ARN target with EcsParameters (applying Input containerOverrides and the awsvpcConfiguration), and the ECS task state machine must materialize the resulting task in ListTasks/DescribeTasks with an ElasticNetworkInterface attachment that reaches ATTACHED and names a networkInterfaceId, with the EC2 network-interface state carrying Association.PublicIp exactly when AssignPublicIp is ENABLED.

Note: open issues 20261217T071158Z-ecs-events-iam-an-eventbridge-rule-s-ecs.md, 20261217T040703Z-ecs-events-iam-an-eventbridge-rule-s-fargate-2d97c9.md, 20261217T024031Z-ecs-events-iam-an-eventbridge-rule-s-fargate.md, 20261217T010516Z-ecs-events-iam-an-eventbridge-launched-ecs-task-never-reaches-a.md, 20261216T202848Z-ecs-events-iam-an-eventbridge-launched-ecs-task.md and 20261216T175229Z-ecs-events-iam-an-eventbridge-rule-with-fargate.md describe a similar area but none of them owns this check's replay key, so it is filed here.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip

## Evidence
Expected (AWS): PutTargets accepted -> each matching PutEvents triggers one ecs:RunTask per target -> ListTasks/DescribeTasks return one task per target, each echoing its SIM2REAL_TARGET containerOverride, each with an Attachment type='ElasticNetworkInterface' reaching status='ATTACHED' and details.networkInterfaceId='eni-...'; ec2:DescribeNetworkInterfaces on the ENABLED target's ENI reports Association.PublicIp as a globally routable address, and on the DISABLED twin's ENI reports no Association.PublicIp.

Actual (emulator): PutTargets -> FailedEntryCount 0; every PutEvents -> FailedEntryCount 0; ecs:ListTasks (RUNNING and STOPPED) plus ecs:DescribeTasks never return any task carrying a SIM2REAL_TARGET override, so the check's 420s launch-wait loop never breaks and the run ends as 'Error: the check timed out: its process outlived its 60s budget and was killed'. Neither the ENI attachment assertion nor the public-IP assertion is ever reached.

## Steps to Reproduce
1. ecs:CreateCluster.
2. iam:CreateRole for a task role trusting ecs-tasks.amazonaws.com, and an EventBridge role trusting events.amazonaws.com with an inline policy allowing ecs:RunTask on * and iam:PassRole on the task role ARN.
3. ecs:RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512 and one essential container.
4. events:PutRule on the default bus with EventPattern {"source":["<tok>"]}.
5. events:PutTargets with two targets on that rule, both Arn=<clusterArn>, RoleArn=<eventsRole>, EcsParameters.LaunchType=FARGATE, TaskDefinitionArn=<td>, NetworkConfiguration.awsvpcConfiguration={Subnets:[subnet],SecurityGroups:[sg]} — one with AssignPublicIp=ENABLED and Input containerOverrides env SIM2REAL_TARGET=public, the other with AssignPublicIp=DISABLED and SIM2REAL_TARGET=private.
6. events:PutEvents with Source=<tok>, DetailType='deploy', Detail='{}'.
7. Poll ecs:ListTasks (desiredStatus RUNNING then STOPPED) + ecs:DescribeTasks: no task with a SIM2REAL_TARGET override ever appears.
8. Expected: one task per target, each with an ElasticNetworkInterface attachment at ATTACHED; ec2:DescribeNetworkInterfaces shows Association.PublicIp only for the ENABLED target's ENI.
