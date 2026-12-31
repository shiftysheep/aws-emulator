Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.colocated-agents-each-get-own-execution-role-credentials bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance bedrock-agentcore__ec2.delete-capacity-provider-session-unknown-id-rejected-and-instance-kept bedrock-agentcore__ec2.first-invoke-creates-ebs-volume-in-own-account-mounted-into-agent
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|RuntimeClientError
Issue-Key: bedrock-agentcore__ec2.first-invoke-creates-ebs-volume-in-own-account-mounted-into-agent|run#20|AssertionError|assert "error" not in seen, f"the agent could not use {_MOUNT}: {seen!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__ec2: a deployed agent runtime has no host network and no host filesystem, so every EC2-backed runtime scenario fails with RuntimeClientError OSError (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntime

## Description
Two independent root causes: the agent code the emulator runs for InvokeAgentRuntime executes in a sandbox with neither network nor filesystem access, and the failure is surfaced to the caller as a RuntimeClientError.

Cause 1 of 2: the deployed agent cannot open a network connection.
AWS: recorded behavior only — the deployed agent runs inside the runtime's managed compute with network egress, so it can call AWS endpoints (reading its own execution-role credentials, describing/terminating its managed instance, provisioning in its own subnet) and InvokeAgentRuntime returns the agent's answer.
Emulator: InvokeAgentRuntime fails with RuntimeClientError "the deployed agent raised OSError: a Lambda function in this emulator has no host network to reach".
Why: no agent that talks to any AWS API can run at all; the per-agent execution-role credential isolation, hidden managed-instance provisioning and capacity-provider session teardown are all unreachable, and the caller sees a client-error class for an emulator limitation.
Fix: the agent-runtime execution sandbox's network egress (the InvokeAgentRuntime execution path that runs the deployed code).
Traces: bedrock-agentcore__ec2.colocated-agents-each-get-own-execution-role-credentials, bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet, bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance, bedrock-agentcore__ec2.delete-capacity-provider-session-unknown-id-rejected-and-instance-kept.

Cause 2 of 2: the deployed agent cannot use its mounted filesystem.
AWS: recorded behavior only — the first invoke creates the EBS volume in the caller's own account and mounts it into the agent, which can read and write /mnt/workspace.
Emulator: the agent answers {'error': "OSError(38, 'a Lambda function in this emulator has no host filesystem to reach')"} for /mnt/workspace.
Why: agents that persist anything to their mounted volume cannot run, and the volume-in-own-account contract is unobservable.
Fix: the agent-runtime execution sandbox's filesystem mount.
Traces: bedrock-agentcore__ec2.first-invoke-creates-ebs-volume-in-own-account-mounted-into-agent.

## Evidence
Cause 1 — botocore.errorfactory.RuntimeClientError: An error occurred (RuntimeClientError) when calling the InvokeAgentRuntime operation: the deployed agent raised OSError: a Lambda function in this emulator has no host network to reach (4 checks).
Cause 2 — AssertionError: the agent could not use /mnt/workspace: {'error': "OSError(38, 'a Lambda function in this emulator has no host filesystem to reach')", 'keys': ['text']}.

## Steps to Reproduce
1. CreateAgentRuntime with agent code that calls an AWS API (e.g. STS GetCallerIdentity or EC2 DescribeInstances) and InvokeAgentRuntime (cause 1).
2. CreateAgentRuntime with a filesystem configuration and agent code that writes to /mnt/workspace, then InvokeAgentRuntime (cause 2).
