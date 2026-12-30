Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal
Issue-Key: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal|_drop_role#5|Timeout|_call_with_retry(lambda: iam.delete_role(RoleName=role), codes=("DeleteConflict",),
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# ec2__ssm: the security-group source-group data-plane flow never settles — in-guest Run Command probes never return, check killed at its 60s budget

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the flow that proves an EC2 security-group source-group rule admits only member instances — and that a non-member's packet is DROPPED (connect timeout) rather than refused — never completes; the check is killed at its budget without reaching a single assertion.

AWS: Smithy (com.amazonaws.ssm#AmazonSSM): SendCommand(DocumentName=AWS-RunShellScript, InstanceIds, Parameters) returns Command.CommandId; GetCommandInvocation(CommandId, InstanceId) returns Status (enum CommandInvocationStatus: Pending, InProgress, Delayed, Success, Cancelled, TimedOut, Failed, Cancelling) with StandardOutputContent (@length max 24000) and StandardErrorContent (@length max 8000). On AWS a node that DescribeInstanceInformation reports PingStatus 'Online' actually executes the script and the invocation advances to a terminal status within seconds, with the guest's stdout in StandardOutputContent. Recorded behavior only for the data-plane semantics the flow asserts: in one VPC (10.83.0.0/16, subnet 10.83.1.0/24, server at 10.83.1.10, t3.micro guests) whose server group admits its OWN group as source on 8080 and 8081, a member guest's probe to :8080 connects, the member's probe to the admitted-but-unlistened :8081 is REFUSED (connection refused), and a non-member guest's probe to :8080 TIMES OUT because the group drops it silently. Those three outcomes are the point of the surface: admitted vs refused vs dropped.

Emulator: the replay reports 'Error: Check timed out after 60.0s'. No leg's outcome is ever observed — some step in the flow never converges: either the guests never become managed nodes, or a SendCommand invocation never leaves Pending/InProgress so GetCommandInvocation never returns a terminal Status with the probe's RESULT line, or the in-guest probe itself never returns. Nothing in the replay shows a refusal or an error response; the flow simply hangs.

Why: a client that diagnoses reachability through managed-node commands gets no answer at all. It cannot distinguish 'admitted', 'refused' and 'silently dropped' — the exact distinction security-group troubleshooting depends on — and a node the emulator advertises as Online that never completes an invocation makes the Online signal untrustworthy.

Fix: the SSM Run Command execution path for EC2 guests (SendCommand accepting the invocation and the invocation state machine behind GetCommandInvocation advancing to a terminal CommandInvocationStatus with StandardOutputContent/StandardErrorContent populated), together with the EC2 security-group data-plane enforcement it probes (a non-member's packet dropped silently, an admitted-but-unlistened port refused).

Note: the open issue 20261221T090158Z-ec2-ssm-the-security-group-source-group-data.md describes this same flow but the replay report does not mark this check as owned by it (its recorded replay key no longer matches the current failure frame), so the failure is filed here; whoever fixes that issue should re-replay this check. The open issues 20261222T143203Z-ec2-ssm-2-causes-a-run-command-script.md and 20261223T050836Z-ec2-ssm-vpc-peering-data-plane-check-over-ssm-run.md own sibling guest-network checks in this service and do not carry this check's key either.

Traces: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal.

## Evidence
Replay report, service heading '### ec2__ssm' (not marked ALREADY FILED and not marked OWNED by):

[mismatch] ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal
  Error: Check timed out after 60.0s

No assertion in the check was reached, so no status, error code or payload was compared.

Expected (AWS):
  - SendCommand(InstanceIds=[<guest>], DocumentName='AWS-RunShellScript', Parameters={'commands': [...]}) -> 200 with Command.CommandId
  - GetCommandInvocation(CommandId, InstanceId) -> 200 with Status='Success' and StandardOutputContent carrying the probe's single RESULT line
  - member -> 10.83.1.10:8080 connects (RESULT=OPEN ...); member -> :8081 refused (connection refused); non-member -> :8080 times out (dropped, not refused)

Actual (emulator): the flow never reaches a terminal invocation; the check process is killed at the 60.0s budget with none of the three legs observed. The addresses, ports and 60.0s budget above are this flow's fixture values; the requirement is that every invocation reach a terminal CommandInvocationStatus with the guest's stdout, and that the group admit/refuse/drop distinction be observable.

## Steps to Reproduce
1. Create VPC 10.83.0.0/16 with subnet 10.83.1.0/24; launch a t3.micro server at 10.83.1.10 plus a member and a non-member t3.micro client, each with an instance profile carrying AmazonSSMManagedInstanceCore.
2. Authorize the server's security group to admit its OWN group as source on TCP 8080 and 8081; start a listener only on 8080.
3. Poll DescribeInstanceInformation until each guest reports PingStatus 'Online'.
4. SendCommand(DocumentName='AWS-RunShellScript') a socket probe from the member to 10.83.1.10:8080 and :8081, and from the non-member to :8080, then poll GetCommandInvocation(CommandId, InstanceId) for each.
5. Observe that no invocation reaches a terminal Status with StandardOutputContent, and the check is killed at its 60.0s budget before any leg is asserted.

Replay: run_behavioral_suite and re-run ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal.
