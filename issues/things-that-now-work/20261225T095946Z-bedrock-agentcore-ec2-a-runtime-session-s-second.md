Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet
Issue-Key: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet|run#32|AssertionError|assert again == {"host": instance["PrivateDnsName"], "served": first["served"] + 1}, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: 25e9b801885ed8116f4d59a9a3f9a5281a808b2d

# bedrock-agentcore__ec2: a runtime session's second InvokeAgentRuntime starts a fresh agent process instead of reaching the one already running on the session's managed instance

> _Note: this issue was identified against the code base at commit `25e9b801885ed8116f4d59a9a3f9a5281a808b2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntime

## Description
One net-new root cause.

Cause 1 of 1: a second InvokeAgentRuntime carrying the SAME runtimeSessionId as the first does not reach the agent process the first call started — the agent's per-process state is back at its initial value, i.e. a brand new process served the second call, even though it runs on the same managed instance host.

AWS: recorded behavior only for the session/process binding (the Smithy model binds InvokeAgentRuntime POST /runtimes/{agentRuntimeArn}/invocations @http code 200, with runtimeSessionId an @idempotencyToken request header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id of @length 33-256 echoed back on the response, plus RetryableConflictException httpError 409 @retryable while a session is still provisioning; it models nothing about process lifetime). The recording shows that a session's first invoke provisions one managed EC2 instance for the session and runs the agent process on it, and every later invoke on the SAME runtimeSessionId is handed to that SAME still-running process: the agent's in-process counter advances monotonically across calls (second call reports the first call's count plus one) and the reported host stays the instance's PrivateDnsName. A runtime session is a sticky, long-lived microVM/process that lives until the session ends (StopRuntimeSession/DeleteCapacityProviderSession or session timeout), not a per-request sandbox.

Emulator: the first invoke is served correctly — one live managed instance is listed for the session with the right InstanceType, SubnetId/VpcId, security group, Operator {Managed: true, Principal: bedrock-agentcore.amazonaws.com} and bedrock-agentcore:runtime-session-id tag, it is hidden from a DescribeInstances without IncludeManagedResources, and the first reply's host equals the instance's PrivateDnsName. The second invoke on that same runtimeSessionId answers 200 with the host unchanged but the agent's served counter reset to its first value: the check reads `{'host': 'ip-10-71-1-4.us-west-2.compute.internal', 'served': 1}` where AWS answers `{'host': <same PrivateDnsName>, 'served': 2}` (the recorded first call's value plus one). Hypothesis: the handler spawns/starts the agent per invocation rather than looking up the process already bound to the runtime session and forwarding the payload to it.

Why: a client relying on AWS's behavior treats a runtime session as continuous state — conversation history, loaded models, open file handles, caches and anything the agent keeps in memory between turns. Against the emulator every turn is served by a fresh process, so the second turn of a conversation has forgotten the first, any warm-up the agent performed on its first call is paid again on every call, and an agent that writes session-scoped state to process memory (the documented reason for passing a stable runtimeSessionId at all) silently loses it. Nothing in the response signals the restart, so the client sees a successful call with wrong state rather than an error it could retry.

Fix: the InvokeAgentRuntime handler for a capacity-provider-backed runtime and the state that records a runtime session's managed instance and the agent process on it — resolve the existing session's process from runtimeSessionId and forward the payload to it, only starting a process when the session has none (and answering RetryableConflictException while that start is in flight).

NOTE on existing open issues: none of the open bedrock-agentcore__ec2 issues cover this cause, and the replay report does not mark this check OWNED by any of them. 20261224T082503Z-bedrock-agentcore-ec2-the-capacity-provider-backed-first.md binds this same check to 'Check timed out after 60.0s' with no assertion evaluated; the prefix now settles and the check reaches its assertions, so the failure has moved past that key to this one. 20261220T153922Z-bedrock-agentcore-ec2-a-capacity-provider-backed-runtime.md and 20261220T105856Z-bedrock-agentcore-ec2-an-invoked-capacity-provider-backed.md bind it to 'managed instance listed: condition not reached; last read []' — the instance IS now listed with every graded property correct, so those keys no longer describe what fails. 20261216T200854Z-bedrock-agentcore-ec2-a-deployed-agent-runtime-has.md and 20261221T090158Z-bedrock-agentcore-ec2-the-deletecapacityprovidersession-flow-never-settles.md describe neighbouring failure modes of the same prefix (no host network/filesystem; the delete-session flow never settling) and not this one.

Traces: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet.

## Evidence
Expected (recorded AWS run): after the session's first InvokeAgentRuntime returns `{'host': <instance PrivateDnsName>, 'served': 1}`, a second InvokeAgentRuntime with the same runtimeSessionId returns `{'host': <the same PrivateDnsName>, 'served': 2}` — the same process on the same instance, its in-process counter advanced by one.

Actual (emulator): `File check_bedrock_agentcore__ec2_first_invoke_provisions_hidden_managed_instance_in_own_subnet.py, line 126, in run -> AssertionError: the session's second call should reach the same process on the same instance: {'host': 'ip-10-71-1-4.us-west-2.compute.internal', 'served': 1}`. The host matches the listed managed instance, but `served` is 1 instead of 2, so the second call was served by a newly started process. (The host name and the 10.71.x address are this run's generated values, not a requirement; the requirement is that the counter advances and the host is unchanged.) Every earlier assertion in the check passed: exactly one live managed instance, InstanceType m5.large, the provider's SubnetId/VpcId and security group, Operator.Managed=true with Principal bedrock-agentcore.amazonaws.com, the bedrock-agentcore:runtime-session-id tag equal to the session id, first['host'] == PrivateDnsName, and nothing listed by DescribeInstances without IncludeManagedResources.

## Steps to Reproduce
1. Build and boot the emulator and replay simparity-behavioral-aws-v1 (check bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet).
2. ec2: create a VPC, one subnet in a zone offering m5.large, an S3 gateway VPC endpoint, and a security group. s3: upload a zip whose agent answers each POST with {"host": socket.gethostname(), "served": <count of POSTs this process has served>}. iam: create the capacity-provider operator role and the runtime execution role.
3. bedrock-agentcore-control: CreateCapacityProvider (operator role, allowedInstanceTypes=['m5.large'], that subnet/group) and poll until READY; CreateAgentRuntime on that provider with the zip and poll until READY.
4. bedrock-agentcore: InvokeAgentRuntime with a fresh runtimeSessionId (retrying RetryableConflictException). Note the reply's `served` value and the managed instance's PrivateDnsName from ec2 DescribeInstances(Filters=[{'Name':'tag:bedrock-agentcore:capacity-provider-id','Values':[<providerId>]}], IncludeManagedResources=True).
5. bedrock-agentcore: InvokeAgentRuntime AGAIN with the SAME runtimeSessionId.
Observed: the second reply carries the same host but `served` back at 1 — a fresh process served it. Expected: the same host and `served` incremented by one, i.e. the same process still bound to the session.
