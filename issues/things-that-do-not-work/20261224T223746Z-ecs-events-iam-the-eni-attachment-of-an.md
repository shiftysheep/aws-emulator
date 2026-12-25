Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Key: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip|_await_attached#20|AssertionError|assert att["status"] == "ATTACHED", (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: a184ca37b409253fd5dfa836896ffbacde69cb50

# ecs__events__iam: the ENI attachment of an EventBridge-launched Fargate task with AssignPublicIp DISABLED reports DELETED instead of ATTACHED

> _Note: this issue was identified against the code base at commit `a184ca37b409253fd5dfa836896ffbacde69cb50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: of two identical Fargate targets on one EventBridge rule, the one whose awsvpcConfiguration sets AssignPublicIp=DISABLED launches a task whose ElasticNetworkInterface attachment goes to DELETED without ever being reported ATTACHED, while its AssignPublicIp=ENABLED twin reaches ATTACHED.

  AWS: Smithy: ECS Attachment.status documents the valid values PRECREATED, CREATED, ATTACHING, ATTACHED, DETACHING, DETACHED, DELETED and FAILED, and Attachment.details for an elastic network interface carries the network interface id, MAC address, subnet id and private IPv4 address. For a task using the awsvpc network mode, the ElasticNetworkInterface attachment settles at ATTACHED once the ENI is provisioned and bound to the task, and only reaches DELETED after the task has stopped and its ENI has been released — DELETED is a post-stop state, not the resting state of a launched task. AwsVpcConfiguration.assignPublicIp governs exactly one thing: whether that ENI is given a public IPv4 address; it does not change the attachment's lifecycle, so an identical task with DISABLED attaches the same way as one with ENABLED and merely has no public IP on its ENI.
  Emulator: with both targets on the same rule and the same task definition, subnets and security groups, the ENABLED target's task reached attachment status ATTACHED (that wait passed), but the DISABLED target's task reported {'id': ..., 'type': 'ElasticNetworkInterface', 'status': 'DELETED', 'details': [subnetId, networkInterfaceId, macAddress, privateIPv4Address]} on the first DescribeTasks that showed a terminal attach state — a fully detailed ENI record carrying status DELETED, never ATTACHED. The emulator therefore makes the attachment lifecycle depend on assignPublicIp (or tears the no-public-IP task down immediately), and the public-IP differential the scenario exists to grade — a real public IP on the ENABLED ENI and none on the DISABLED one — can never be read.
  Why: a client that waits for the ElasticNetworkInterface attachment to reach ATTACHED before reading the task's ENI (to look up its IP, register it as an ALB ip target, or attach it to anything) sees a DELETED attachment and must conclude the task died, even though the task was launched exactly as AWS would launch it; every private-subnet Fargate workload (the normal production shape) becomes unobservable while its public-subnet twin works.
  Fix: the ECS task-launch / attachment state machine (the component that transitions an awsvpc task's ElasticNetworkInterface attachment through CREATED -> ATTACHING -> ATTACHED and only to DELETED when the task stops) and DescribeTasks' serialization of that attachment; assignPublicIp must affect only the ENI's public address, not the attachment status.
  Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

Related but not covering: the open issues 20261224T204232Z-ecs-events-iam-an-eventbridge-rule-s-fargate-faf349.md, 20261224T165702Z-ecs-events-iam-an-eventbridge-ecs-target-s--r2.md and 20261224T160323Z-ecs-events-iam-an-eventbridge-rule-s-fargate-0c8824.md all describe the earlier symptom that the rule's ECS targets launch NO observable task. Here both targets did launch tasks and one ENI did reach ATTACHED, so the failure now sits in the attachment lifecycle of the DISABLED task; none of those issues carries this check's replay key.

## Evidence
Check ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip [mismatch]

Expected: for each of the two tasks launched by the rule's ECS targets, DescribeTasks reports an attachment of type 'ElasticNetworkInterface' whose status is 'ATTACHED' (the check accepts ATTACHED/DELETED/FAILED as terminal and requires ATTACHED), so that the ENI id can be resolved and its public IP compared (global IP for AssignPublicIp=ENABLED, none for DISABLED).

Actual:
  File "check_ecs__events__iam_...py", line 68, in run
    private_eni = _eni_id(_await_attached(ctx, cluster_arn, launched["private"][0]["taskArn"]))
  File "...", line 263, in _await_attached
    assert att["status"] == "ATTACHED"
  AssertionError: ENI attachment for task <task ARN> ended 'DELETED' instead of ATTACHED: {'id': ..., 'type': 'ElasticNetworkInterface', 'status': 'DELETED', 'details': [{'name': 'subnetId', ...}, {'name': 'networkInterfaceId', 'value': 'eni-...'}, {'name': 'macAddress', ...}, {'name': 'privateIPv4Address', ...}]}

The ENABLED twin's task passed the same wait on the preceding line, so only the DISABLED target's attachment diverges. (Ids, ARNs, MACs and IPs above are this run's generated values, not requirements.)

## Steps to Reproduce
1. Create an ECS cluster, a task role, an EventBridge invocation role allowing ecs:RunTask and iam:PassRole, and register a Fargate task definition (awsvpc).
2. PutRule(EventPattern={"source":[<token>]}, State='ENABLED').
3. PutTargets with two ECS targets on that rule, identical except for EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp — 'ENABLED' on one, 'DISABLED' on the other — each passing a distinct SIM2REAL_TARGET container-override environment value; FailedEntryCount is 0.
4. PutEvents an event matching the pattern and poll ListTasks/DescribeTasks until a task exists for each target.
5. For each task, poll DescribeTasks for the ElasticNetworkInterface attachment: the ENABLED target's task reports status 'ATTACHED', the DISABLED target's task reports status 'DELETED' with full ENI details instead of ever reporting ATTACHED.
