Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ecs__events__iam: an EventBridge ECS target's AssignPublicIp never reaches a task ENI — no task is observable for either target

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an event matching a rule with two Fargate ECS targets does not produce the two tasks whose ENIs carry (and do not carry) a public IP; nothing is observable within the budget.
AWS: an ECS target with EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp=ENABLED launches a task whose ElasticNetworkInterface attachment reaches ATTACHED and whose ENI really has a public IP — DescribeNetworkInterfaces reports Association.PublicIp with a globally routable address — while an identical twin target with AssignPublicIp=DISABLED launches a task whose ENI has no Association.PublicIp at all. AssignPublicIp is not an echo: it governs the real ENI. (Smithy: EventBridge Target.EcsParameters.NetworkConfiguration; ECS awsvpc task networking — recorded behavior for the ENI-level outcome.)
Emulator: the check is killed at its 60 s process budget — "the check timed out: its process outlived its 60s budget and was killed". Hypothesis: the poll it is killed in waits for one marked task per target (ListTasks/DescribeTasks matching the SIM2REAL_TARGET container override), republishing the event; the EventBridge ECS target never launches the tasks, or they never gain an ElasticNetworkInterface attachment that reaches ATTACHED, so neither the ENABLED nor the DISABLED assertion is graded.
Why: a client that gives a scheduled/event-driven Fargate task a public IP so it can pull images or reach the internet, and a twin that must stay private, gets no observable difference — and in fact no observable task. Networking behavior that AWS enforces on the ENI cannot be verified or relied on, and nothing is refused to signal the gap.
Fix: the EventBridge ECS-target RunTask path (launching the task with the target's EcsParameters) and the awsvpc ENI attachment it creates — the attachment reaching ATTACHED with a networkInterfaceId, and AssignPublicIp governing whether that ENI gets an EC2 Association.PublicIp.
Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Expected: after PutEvents on the rule, ListTasks/DescribeTasks show one task per target (identified by the SIM2REAL_TARGET container override), each task's ElasticNetworkInterface attachment reaches ATTACHED with a networkInterfaceId 'eni-…', and DescribeNetworkInterfaces reports a global Association.PublicIp for the ENABLED target and none for the DISABLED twin. Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" during the launch poll; the assertion "the targets launched …, expected one task per target" was never reached.

## Steps to Reproduce
1. Create a cluster, an awsvpc/FARGATE task definition and an EventBridge role with ecs:RunTask + iam:PassRole on the task role. 2. PutRule with a source pattern and PutTargets with two ECS targets on the same cluster differing only in AssignPublicIp (ENABLED vs DISABLED), each carrying a distinct SIM2REAL_TARGET container override. 3. PutEvents matching the rule and poll ListTasks/DescribeTasks for one marked task per target — no task is observable; then read each task's ENI with DescribeNetworkInterfaces.
