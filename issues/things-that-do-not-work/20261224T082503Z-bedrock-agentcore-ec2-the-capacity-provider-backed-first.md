Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet
Issue-Key: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet|_instances#17|Timeout|return found
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: 3cdc6be57108af4b9add841116024d8ce49e987a

# bedrock-agentcore__ec2: the capacity-provider-backed first-invoke flow reaches no verdict — the managed-instance provisioning scenario is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `3cdc6be57108af4b9add841116024d8ce49e987a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntime

## Description
Cause 1 of 1: the whole AgentCore Instances capacity-provider data-plane prefix — CreateCapacityProvider -> READY, CreateAgentRuntime (code zip on the provider) -> READY, InvokeAgentRuntime with a fresh runtimeSessionId, then ec2 DescribeInstances(IncludeManagedResources=true) for the session's managed instance — never produces an answer inside the replay budget. The check is killed by the harness at 60.0 s with no assertion ever evaluated, so none of the behaviour it grades (the managed instance's id form, its InstanceType from the provider's allowedInstanceTypes, its SubnetId/VpcId, its security group, its Operator.Managed/Operator.Principal, its bedrock-agentcore:runtime-session-id tag, its PrivateDnsName matching the host the agent reports, its invisibility to a plain DescribeInstances, and the session's second InvokeAgentRuntime reaching the same process) is exercised at all. Failing check id for this cause: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet.

NOTE on existing open issues: 20261220T153922Z-bedrock-agentcore-ec2-a-capacity-provider-backed-runtime.md names this check in its Issue-Trace-Ids, but its replay keys bind the check to an `AssertionError: managed instance listed: condition not reached; last read []` at `_wait#17`, and the replay report does NOT mark this check OWNED by it — the failure mode has moved from 'reaches the wait assertion and reads an empty instance set' to 'never reaches any assertion at all', so that issue's keys no longer cover it. 20261220T105856Z-bedrock-agentcore-ec2-an-invoked-capacity-provider-backed.md and 20261216T200854Z-bedrock-agentcore-ec2-a-deployed-agent-runtime-has.md describe neighbouring failure modes of the same prefix and do not cover it either. A fixer should treat this issue and 20261220T153922Z as the same root cause and close them together; this one additionally requires the prefix to SETTLE, not merely to answer, because today no verdict is reached.

AWS: recorded behavior only — the bedrock-agentcore Smithy model binds InvokeAgentRuntime (POST /runtimes/{agentRuntimeArn}/invocations, 200, output header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id echoing the session, errors incl. RetryableConflictException httpError 409 retryable while a session provisions) and DeleteCapacityProviderSession (DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId}, 202, required output members capacityProviderArn/sessionId/status of enum CapacityProviderSessionStatus), but models nothing about the EC2 side effect. The recording shows the whole prefix completing promptly: CreateCapacityProvider settles READY, CreateAgentRuntime settles READY, the first InvokeAgentRuntime for a fresh runtimeSessionId (after at most a few RetryableConflictException retries) returns the agent's reply, and ec2 DescribeInstances filtered on tag:bedrock-agentcore:capacity-provider-id with IncludeManagedResources=true then lists exactly one live managed instance for that session.

Emulator: the check never reaches a single assertion — the runner kills it at the 60.0 s budget somewhere inside the create/settle/invoke prefix. The report's only detail for this check is `Check timed out after 60.0s`; unlike the sibling checks in this service pair, no AssertionError or ClientError is produced, so the emulator's answer for every graded property is unknown.

Why: a client that stands up an AgentCore Instances capacity provider and a runtime on it cannot get to the point of using it. Every call after the stall blocks, so an SDK caller or CDK/Terraform-style driver that provisions a provider, a runtime and a session in one sequence hangs rather than failing fast, and the compute it is billed for is never observable — it cannot be described, tagged, drained or terminated. A caller's own cleanup ("terminate every instance tagged with my capacity provider id") finds nothing and silently leaks or mis-reports capacity.

Fix: the bedrock-agentcore CreateCapacityProvider / CreateAgentRuntime status-settling path and the InvokeAgentRuntime handler for a capacity-provider-backed runtime (it must either settle and materialise the session's managed instance promptly or answer RetryableConflictException while it provisions, rather than leaving the flow unsettled), together with the state that records a runtime session's managed instance and the ec2 DescribeInstances handler's IncludeManagedResources handling that must return it when and only when that flag is set.

Traces: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet.

## Evidence
Expected (recorded AWS run): the prefix settles well inside the check's own waits (capacity provider create 300 s, agent runtime create 900 s, managed instance listed 120 s) and the check proceeds to its assertions — ec2 DescribeInstances(Filters=[{'Name': 'tag:bedrock-agentcore:capacity-provider-id', 'Values': [<providerId>]}], IncludeManagedResources=True) lists exactly one live instance whose InstanceType is the provider's allowed type, whose SubnetId/VpcId are the provider's own, whose SecurityGroups contain the provider's group, whose Operator is {Managed: true, Principal: 'bedrock-agentcore.amazonaws.com'}, whose Tags carry bedrock-agentcore:runtime-session-id = the session id, and whose PrivateDnsName equals the host the agent reports; the same DescribeInstances WITHOUT IncludeManagedResources lists none of them; the session's second InvokeAgentRuntime answers {'host': <that PrivateDnsName>, 'served': first['served'] + 1}.

Actual (emulator): no verdict at all. The replay report's entire detail for bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet is `Error: Check timed out after 60.0s` — the harness killed the run before any of the assertions above were evaluated, so not one of the graded properties was observed.

## Steps to Reproduce
1. Build and boot the emulator and replay simparity-behavioral-aws-v1 (check bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet).
2. ec2: create a VPC, one subnet in a zone offering m5.large, an S3 gateway VPC endpoint on the main route table, and a security group.
3. s3: create a private bucket and upload the agent code zip. iam: create the operator role (trusts bedrock-agentcore.amazonaws.com, BedrockAgentCoreRuntimeInstancesOperatorRolePolicy attached) and an execution role allowed s3:GetObject on that bucket plus the runtime log-group writes.
4. bedrock-agentcore-control: CreateCapacityProvider with permissionsConfiguration.capacityProviderOperatorRoleArn set, ec2Configuration.launchTemplateSource.launchParameters.instanceRequirements.allowedInstanceTypes=['m5.large'] and vpcConfiguration naming that subnet/group; poll GetCapacityProvider until status leaves CREATING.
5. bedrock-agentcore-control: CreateAgentRuntime with codeConfiguration pointing at the zip (PYTHON_3_13, entryPoint ['agent.py']) and capacityProviderConfiguration.capacityProviderArn set; poll GetAgentRuntime until status leaves CREATING/UPDATING.
6. bedrock-agentcore: InvokeAgentRuntime with a fresh runtimeSessionId, retrying RetryableConflictException.
7. ec2: DescribeInstances(Filters=[{'Name': 'tag:bedrock-agentcore:capacity-provider-id', 'Values': [<providerId>]}], IncludeManagedResources=True), paged.
Observed: the run never gets through steps 4-7 — it is killed at the 60 s harness budget with no assertion evaluated. Expected: the prefix settles and step 7 lists the one managed instance hosting the session, while the same call without IncludeManagedResources lists none.
