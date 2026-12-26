Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint
Issue-Key: ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint|_arms#7|AssertionError|assert inv1["ResponseCode"] == 0, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ec2__s3__ssm: the managed-node guest has no aws CLI, so S3 access through the gateway endpoint cannot run

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the emulator's managed-node guest image does not provide the aws CLI.
AWS: recorded behavior only. On an Amazon Linux managed node the aws CLI is present; a Run Command script that writes an object through a VPC gateway endpoint and reads it back returns rc 0 with the object's checksum, and the same command fails only where routing forbids it.
Emulator: every aws invocation in the guest ends rc 127 with stderr "sh: aws: command not found", so the whole probe reports PUTRC/GETRC 127 and no S3 call is ever attempted — the check cannot distinguish "blocked by routing" from "no CLI".
Why: every in-guest scenario that reaches an AWS API through the CLI (gateway-endpoint reachability, IMDS-credential flows, data-plane jobs) fails for a reason that has nothing to do with the behavior under test, so endpoint and routing fidelity is unobservable from inside a node.
Fix: the managed-node guest environment (provide the aws CLI in the guest image, or implement it in the guest shell).
Traces: ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint.

## Evidence
AssertionError: the write through the gateway endpoint failed: rc=127 payload={'IMDSV1': '401', 'IID': 'i-0223b0dc0f48e2905', 'PUTSHA': 'e3b0c442...', 'PUTRC': '127', 'GETRC': '127', 'GETSHA': '', 'INET': '', 'put_stderr': 'sh: aws: command not found\n', 'get_stderr': 'sh: aws: command not found\n'}.

## Steps to Reproduce
Launch a private instance with an SSM-capable instance profile and a VPC S3 gateway endpoint, then SendCommand a script that runs `aws s3api put-object` / `get-object` in the guest and read StandardErrorContent. Re-run the check in trace_ids.
