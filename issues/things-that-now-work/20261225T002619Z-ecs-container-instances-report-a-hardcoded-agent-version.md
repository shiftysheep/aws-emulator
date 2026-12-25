Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-instance-attributes-agent-update-deregister
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-instance-attributes-agent-update-deregister
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].versionInfo.agentVersion
Issue-Key: ecs|UpdateContainerAgent|2xx->2xx|$.containerInstance.versionInfo.agentVersion
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b

# ECS container instances report a hardcoded agent version, so registration and UpdateContainerAgent both diverge

> _Note: this issue was identified against the code base at commit `0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerAgent

## Description
TWO net-new causes, one root cause: the ECS container-agent version the emulator attaches to a container instance is a constant it chose independently of the agent version the recorded registration reports, so every read of ContainerInstance.versionInfo.agentVersion disagrees with AWS -- both on the plain DescribeContainerInstances read and on the version UpdateContainerAgent reports back. Both steps are 200 on each side; the divergence is body-only, so no error code or message is in play.

Cause 1 of 2 -- DescribeContainerInstances reports the wrong agent version.
AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): ContainerInstance.versionInfo -> VersionInfo, whose member agentVersion is documented as 'The version number of the Amazon ECS container agent.' The model does not fix any value, so the concrete version is recorded behavior only: the recording shows the instance reporting the agent version the host actually joined with, '1.95.0', consistently across the fixture's reads.
Emulator: answers 200 with versionInfo.agentVersion '1.97.0'. Replay detail verbatim: '$.containerInstances[0].versionInfo.agentVersion: value_mismatch (expected \'1.95.0\', got \'1.97.0\')'.
Why: a client that gates on the agent version -- an agent-version precondition for a feature, an inventory reconciliation, or an upgrade check comparing the running agent against the published/recommended one -- reads a version the instance is not running, and will skip or force an upgrade on the wrong hosts.
Fix: the container-instance registration/representation in the ecs crate's state -- the agentVersion recorded at RegisterContainerInstance and served by DescribeContainerInstances must come from the instance's actual agent/image metadata rather than an unrelated hardcoded constant.
Traces: ecs-container-instance-attributes-agent-update-deregister#task#10.

Cause 2 of 2 -- UpdateContainerAgent reports the same constant instead of the instance's agent version.
AWS: Smithy: UpdateContainerAgent(cluster, containerInstance required) -> UpdateContainerAgentResponse.containerInstance : ContainerInstance, errors include NoUpdateAvailableException and UpdateInProgressException (all httpError 400, defaulted). The recording shows the returned containerInstance carrying the same agent version the instance reports elsewhere in the fixture, '1.95.0' -- i.e. the response is consistent with the instance's recorded state.
Emulator: answers 200 with containerInstance.versionInfo.agentVersion '1.97.0'. Replay detail verbatim: '$.containerInstance.versionInfo.agentVersion: value_mismatch (expected \'1.95.0\', got \'1.97.0\')'.
Why: a client driving an agent update reads back a version that was never installed and that contradicts what DescribeContainerInstances would report on a correct emulator, so update-completion polling and version assertions settle on a value AWS never served for that instance.
Fix: the UpdateContainerAgent handler in the ecs crate -- it must return the container instance's stored versionInfo (and update it only when it actually models an upgrade) rather than emitting a build-time constant.
Traces: ecs-container-instance-attributes-agent-update-deregister#task#18.

Note: the concrete strings '1.95.0' and '1.97.0' are this corpus's and this emulator's seeded values filling the template; the requirement is that the agentVersion served by DescribeContainerInstances and by UpdateContainerAgent is the version the instance actually registered with and stays consistent across both reads, not that any literal version string is emitted. The nearest open issue, 20261221T131953Z-ecs-ssm-a-container-instance-launched-from-the.md, reports the behavioral (non-wire) form of the same inconsistency against the ECS-optimized-AMI SSM parameter; replay reports owned_by EMPTY for both clusters here, so that issue carries neither replay key and closing it will not exercise these fixture steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 97.2%, 60 mismatched steps). Two ecs clusters on fixture ecs-container-instance-attributes-agent-update-deregister, both stub_path empty and owned_by EMPTY, both status 200 expected and 200 actual:

1. step task#10, DescribeContainerInstances -- detail verbatim: '$.containerInstances[0].versionInfo.agentVersion: value_mismatch (expected '1.95.0', got '1.97.0')'; divergence key service=ecs|DescribeContainerInstances|status=200->200|keys=$.containerInstances[0].versionInfo.agentVersion; affected_count 1.
2. step task#18, UpdateContainerAgent -- detail verbatim: '$.containerInstance.versionInfo.agentVersion: value_mismatch (expected '1.95.0', got '1.97.0')'; divergence key service=ecs|UpdateContainerAgent|status=200->200|keys=$.containerInstance.versionInfo.agentVersion; affected_count 1.

Expected (AWS): versionInfo.agentVersion is the agent version the container instance joined with, served consistently by DescribeContainerInstances and by the containerInstance UpdateContainerAgent returns (recorded instance: '1.95.0').
Actual (emulator): a constant unrelated to the instance's registration, '1.97.0', on both reads.
The two version strings are environment-seeded values filling the template; the requirement is the agreement between the instance's registered agent version and every response that reports it.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() for trace set simparity-wire-aws-v1.
3. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#10: DescribeContainerInstances for the registered instance and read containerInstances[0].versionInfo.agentVersion -- it is the emulator's hardcoded version, not the version the instance registered with.
4. Same fixture, step task#18: UpdateContainerAgent for that instance and read containerInstance.versionInfo.agentVersion in the 200 response -- the same constant is returned.
5. Confirm the agent version reported at registration and the one returned by UpdateContainerAgent are a build-time constant rather than instance state by registering a second instance and observing the identical value.
6. After fixing, re-replay ecs-container-instance-attributes-agent-update-deregister#task#10 and #task#18.
