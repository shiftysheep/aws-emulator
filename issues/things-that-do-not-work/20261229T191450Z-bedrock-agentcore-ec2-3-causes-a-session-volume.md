Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.session-volume-kept-across-idle-instance-stop-and-reattached-on-resume bedrock-agentcore__ec2.stop-runtime-session-agent-never-in-shared-session-rejected-and-instance-kept bedrock-agentcore__ec2.stop-runtime-session-stops-one-agent-and-keeps-colocated-agent-and-instance
Issue-Key: bedrock-agentcore__ec2.session-volume-kept-across-idle-instance-stop-and-reattached-on-resume|run#16|AssertionError|assert first["mounted"] is True and first["note"] == text, (
Issue-Key: bedrock-agentcore__ec2.stop-runtime-session-agent-never-in-shared-session-rejected-and-instance-kept|run#23|AssertionError|assert untouched["boot"] == first["boot"] and untouched["count"] > first["count"], (
Issue-Key: bedrock-agentcore__ec2.stop-runtime-session-stops-one-agent-and-keeps-colocated-agent-and-instance|run#25|AssertionError|assert kept["host"] == first["host"] and kept["boot"] == neighbour["boot"], (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# bedrock-agentcore__ec2: 3 causes — a session volume is not writable by the agent, and StopRuntimeSession disturbs agents it must leave alone

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopRuntimeSession

## Description
Three causes, all on the AgentCore runtime-session/instance data plane.

Cause 1 of 3: the session's EBS volume is not usable inside the agent. AWS: a runtime session's volume is attached and mounted into the agent's filesystem, so the agent can write a file to it, the volume survives an idle stop of the hosting instance, and the file is readable again after the session resumes. Recorded behavior only. Emulator: the agent's first write fails — the probe reports `{'mounted': False, 'note': None, 'problem': 'OSError', 'fields': ['write']}`, i.e. the mount point is absent and the write raises OSError, so nothing can survive the stop/resume at all. Why: any agent that persists state to its session volume (caches, checkpoints, uploaded files) loses every byte and fails with an I/O error instead of succeeding. Fix: the runtime-session volume attachment/mount path for the agent container on the hosting instance. Failing check: bedrock-agentcore__ec2.session-volume-kept-across-idle-instance-stop-and-reattached-on-resume.

Cause 2 of 3: a refused StopRuntimeSession still disturbs the agent running in the session. AWS: StopRuntimeSession naming an agent that was never part of the shared session is refused, and the refusal is a no-op — the agent actually running in that session keeps the same process (same boot identity) and keeps making progress (its counter advances). Recorded behavior only. Emulator: after the refused stop the running agent no longer satisfies `boot unchanged and count advanced`; the probe reads `{'boot': '3117cbde…', 'count': 2}`, so the refused call restarted or froze the agent it had no business touching. Why: a client that probes a session with a wrong agent id silently kills or stalls the healthy agent in it — a refusal must never mutate state. Fix: the StopRuntimeSession handler's validation order — reject the unknown-agent request before any session/instance mutation. Failing check: bedrock-agentcore__ec2.stop-runtime-session-agent-never-in-shared-session-rejected-and-instance-kept.

Cause 3 of 3: stopping one agent of a colocated pair takes the other down with it. AWS: StopRuntimeSession stops exactly the named agent; a second agent colocated on the same instance keeps its host and its process (its boot identity is the one it had before), and the instance itself is kept. Recorded behavior only. Emulator: the surviving agent fails `kept['host'] == first['host'] and kept['boot'] == neighbour['boot']` — it reports `{'host': 'ip-10-85-4-4…', 'boot': '8c9cb32c…', 'count': 2}`, so the agent that was not stopped lost its process or moved hosts. Why: stopping one tenant's session evicts another tenant's agent that happens to share the instance. Fix: the StopRuntimeSession handler must scope its teardown to the named agent's session, not to the host.

Traces: the three failing check ids listed under each cause.

## Evidence
Cause 1 — Expected: the agent writes a note onto the mounted session volume and reads it back after the idle stop/resume. Actual: AssertionError: the agent did not keep its note on the mounted volume: {'host': 'ip-10-84-4-4.us-west-2.compute.internal', 'mounted': False, 'note': None, 'problem': 'OSError', 'fields': ['write']}
Cause 2 — Expected: after the refused stop, boot identity unchanged and counter advanced. Actual: AssertionError: the refused stop disturbed the agent running in the session: {'host': 'ip-10-86-4-4...', 'boot': '3117cbde79c14dc39c6d0bdcd7ede043', 'count': 2}
Cause 3 — Expected: the colocated agent keeps its host and its pre-stop boot identity. Actual: AssertionError: the agent that was not stopped lost its process or moved: {'host': 'ip-10-85-4-4...', 'boot': '8c9cb32cc0ab4dd8a16e8f01ad251f7f', 'count': 2}

## Steps to Reproduce
1. Deploy an agent runtime and start a runtime session on an EC2-backed host.
2. From the agent, write a file to the session volume mount point, stop the idle instance, resume the session and read the file back — the write raises OSError and the mount is absent.
3. Start a shared session with agent A, then call StopRuntimeSession naming an agent that was never in that session; re-probe A's boot identity and progress counter — they change.
4. Colocate agents A and B on one instance, StopRuntimeSession on A, then probe B — B's host/boot identity no longer match its pre-stop values.
