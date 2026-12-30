Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance
Issue-Key: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance|_run_shell#22|AssertionError|raise AssertionError(f"command on {instance_id} never succeeded within {timeout_s}s: {last!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# cloudformation__ec2__ssm: Run Command invocations on the stack's Online EC2 guests never reach a terminal status, so the security-group rename flow never gets a probe result

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCommandInvocation

## Description
Cause 1 of 1: SSM Run Command invocations sent to the CloudFormation-provisioned EC2 guests of this flow — guests the emulator itself reports as PingStatus 'Online' — never reach a Success invocation and never reach any other terminal status either, so every in-guest network probe the flow depends on is unanswered and the flow drains its whole time budget.

AWS: Smithy (com.amazonaws.ssm#AmazonSSM): SendCommand(InstanceIds, DocumentName='AWS-RunShellScript', Parameters={'commands': [...], 'executionTimeout': ['120']}, TimeoutSeconds=120) returns Command.CommandId; GetCommandInvocation(CommandId, InstanceId) returns Status, a CommandInvocationStatus enum (Pending, InProgress, Delayed, Success, Cancelled, TimedOut, Failed, Cancelling), plus StandardOutputContent (@length max 24000) and StandardErrorContent (@length max 8000), or the modeled refusals InvalidCommandId / InvalidInstanceId / InvocationDoesNotExist (400). On AWS a node reported Online runs the script and the invocation moves Pending/InProgress -> Success within seconds with the script's stdout in StandardOutputContent — here a single 'RESULT=OPEN <token>' or 'RESULT=TIMEOUT' line printed by a python3 socket probe written into the guest. That is what makes a security-group decision observable from inside the guest: an admitted flow returns OPEN, a flow the group does not admit is dropped and returns TIMEOUT. Recorded behavior only for the per-guest timing.

Emulator: the SendCommand/GetCommandInvocation pair never yields a Success invocation for these guests. The check's probe helper loops SendCommand + GetCommandInvocation and returns only on Status=='Success'; it never did, and it never even observed a terminal non-Success status (its last-seen diagnostic stays None), so no StandardOutputContent and no RESULT line ever came back. The unanswered probes consume the flow's budget until the remaining budget collapses to about a second, and the check fails with 'command on <instance-id> never succeeded within <remaining>s: None'. DescribeInstanceInformation had already reported all three instances Online, so the emulator advertises a managed node that then executes nothing.

Why: a client cannot use Run Command as a data-plane probe at all — connectivity and security-group verification, configuration, log or state collection and CI smoke tests all hang on GetCommandInvocation polling instead of receiving a terminal status with stdout. Downstream, the whole CloudFormation lifecycle this flow exercises (create; SecurityGroup GroupName change replacing the group while keeping the instance; the SG-to-SG ingress differential; InvalidGroup.NotFound on the replaced group; delete) can never be observed.

Fix: the SSM Run Command execution path for EC2 guests — the agent-side execution of AWS-RunShellScript on a node the emulator reports Online, and the invocation state machine behind GetCommandInvocation, which must advance the invocation to a terminal CommandInvocationStatus and populate StandardOutputContent/StandardErrorContent.

Note: the open issue 20261130T205630Z-cloudformation-ec2-ssm-in-guest-ssm-run-command.md describes this same check, but the replay report does not mark this failure as owned by it (its recorded replay key no longer matches the current failure frame), so it is filed here; whoever fixes that issue, or 20261115T003554Z-cloudformation-ec2-ssm-ssm-run-command-on-a-cloudformation-provisioned-ec2.md / 20261114T135329Z-cloudformation-ec2-ssm-6-net-new-causes-ssm.md / 20261120T094145Z-cloudformation-ec2-ssm-cloudformation-ssm-on-ec2-flows-never-settle-the.md, should re-replay this check.

Traces: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance.

## Evidence
Replay report, service heading '### cloudformation__ec2__ssm' (not marked ALREADY FILED and not marked OWNED by):

[mismatch] cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance
  File "check_...deploy_ec2_3_group_rename...py", line 460, in _probe
    out = _run_shell(ctx, ssm, from_id, [...])
  File "check_...deploy_ec2_3_group_rename...py", line 455, in _run_shell
    raise AssertionError(f"command on {instance_id} never succeeded within {timeout_s}s: {last!r}")
  AssertionError: command on i-0176eb491c4bb1b5d never succeeded within 1.0s: None

(The instance id and the 1.0s remainder are per-run values; the requirement is the invocation reaching a terminal status with its stdout, not those numbers.)

Expected (AWS), for each guest the stack provisions and DescribeInstanceInformation reports Online:
  SendCommand(InstanceIds=[<id>], DocumentName='AWS-RunShellScript', Parameters={'commands': [...], 'executionTimeout': ['120']}, TimeoutSeconds=120) -> 200 with Command.CommandId
  GetCommandInvocation(CommandId, InstanceId) -> 200 with Status 'Success' and StandardOutputContent containing exactly one line 'RESULT=OPEN <token>' (admitted) or 'RESULT=TIMEOUT' (dropped by the group)

Actual (emulator): no invocation for these instances ever reports Status 'Success', and none reports any other terminal CommandInvocationStatus (last-seen status stays None), so no StandardOutputContent and no RESULT line is produced; the probe loops drain the flow's budget and the next probe fails as above.

## Steps to Reproduce
1. CreateStack with a template building a VPC, subnet, internet gateway + default route, an SSM instance profile, three t3.micro AWS::EC2::Instance resources (target, source, unrelated) and their security groups, where the target's group has a TCP 8080 ingress rule whose UserIdGroupPairs names the source group. Wait for CREATE_COMPLETE.
2. Poll DescribeInstanceInformation for each instance until PingStatus == 'Online' (all three do become Online).
3. SendCommand(DocumentName='AWS-RunShellScript') to the target to start a listener on 8080, then SendCommand to the source and unrelated guests running a python3 socket probe against the target's PrivateIpAddress that prints one 'RESULT=...' line.
4. Poll GetCommandInvocation(CommandId, InstanceId) for each command: no invocation reaches Status 'Success' and none reaches any other terminal status, so no StandardOutputContent/RESULT line is returned.
5. The remaining legs (UpdateStack renaming the target security group, the SG-to-SG ingress differential, the InvalidGroup.NotFound check on the replaced group, the repair probe and DeleteStack) are never reached because the probe loops consume the budget.

Replay: run_behavioral_suite and re-run cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance.
