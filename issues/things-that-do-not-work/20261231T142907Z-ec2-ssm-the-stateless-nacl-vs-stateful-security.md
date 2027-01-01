Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|_inv#5|Timeout|return ssm.get_command_invocation(CommandId=command_id, InstanceId=instance_id)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# ec2__ssm: the stateless-NACL vs stateful-security-group data-plane flow never completes inside its 60 s budget

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the guest-observable check that distinguishes stateless network ACLs from stateful security groups never reaches an answer and is killed at its 60 s budget.
AWS: in a VPC with a client subnet, a server subnet and an interface-endpoint subnet, a client instance driven through SSM Run Command reaches the server on port 8080 while the security group allows only the inbound direction (stateful: the reply is implicit), and the same flow is cut when the network ACL permits only one direction (stateless: the return path needs its own rule). The instances register with SSM, the commands run in the guests and their output is retrievable, all inside a client's normal polling budget. (Recorded behavior only.)
Emulator: the check's process outlives its 60 s budget and is killed with no verdict — no stage of the flow (instances reaching running, registering as SSM managed nodes, or the Run Command invocations returning guest output) produces the answers the check polls for in time.
Why: any client that drives an instance through SSM Run Command to probe in-VPC connectivity hangs instead of getting a result, so NACL-vs-security-group behaviour cannot be observed at all through this emulator.
Fix: the SSM Run Command path on EC2 instances (managed-node registration and command invocation/output) together with the in-VPC packet path the command exercises.
Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful.

## Evidence
Replayed behavioral check ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful failed with 'Check timed out after 60.0s'. The check builds a VPC (10.71.0.0/16) with client (10.71.10.0/24), server (10.71.11.0/24) and endpoint (10.71.20.0/24) subnets, launches t3.micro instances, and drives the client through SSM Run Command to connect to 10.71.11.10:8080 under a security group that allows one direction and under a network ACL that allows one direction. No API refusal was recorded; the run produced no answer for any of the polled conditions before it was killed.

## Steps to Reproduce
1. Boot the emulator and run the behavioral suite; the check ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful is killed at its 60 s budget.
2. Or by hand: create the VPC and the three subnets above, launch two instances with an SSM-capable profile, wait for both to appear as SSM managed nodes, then SendCommand(AWS-RunShellScript) on the client to open a TCP connection to the server's 8080 listener, first with a one-direction security group rule (expected to succeed) and then with a one-direction network ACL entry (expected to fail). Observe that the managed-node registration and/or the command invocations never return a result within a normal client wait.
