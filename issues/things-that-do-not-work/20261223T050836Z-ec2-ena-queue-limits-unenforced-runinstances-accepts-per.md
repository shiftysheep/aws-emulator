Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.m6idn-12xlarge-ena-queue-count-above-thirty-two-rejected ec2.m6idn-4xlarge-ena-queue-count-above-its-per-interface-maximum-rejected ec2.m6idn-4xlarge-ena-queue-sum-above-the-card-pool-rejected ec2.instance-type-change-below-interface-ena-queue-count-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.m6idn-12xlarge-ena-queue-count-above-thirty-two-rejected|run#18|AssertionError|assert code == "InvalidParameterValue", f"{NEXT_POWER_OF_TWO} queues answered {code!r}: {msg!r}"
Issue-Key: ec2.m6idn-4xlarge-ena-queue-count-above-its-per-interface-maximum-rejected|run#17|AssertionError|assert refused == ("InvalidParameterValue", (
Issue-Key: ec2.m6idn-4xlarge-ena-queue-sum-above-the-card-pool-rejected|run#23|AssertionError|assert refused == ("InvalidParameterValue",
Issue-Key: ec2.instance-type-change-below-interface-ena-queue-count-rejected|_error#28|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: a97e3c8ac465feab2481e8e4309f7a1e2175d2a4

# EC2 ENA queue limits unenforced: RunInstances accepts per-interface and card-pool overflows, ModifyInstanceAttribute accepts a type change below the held queue count (4 causes)

> _Note: this issue was identified against the code base at commit `a97e3c8ac465feab2481e8e4309f7a1e2175d2a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Four net-new root causes in the EC2 emulator's flexible-ENA-queue handling. All four are grounded in behavioral checks that are NOT marked ALREADY FILED or OWNED in the replay report. The open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md owns many neighbouring ENA checks, but it does not carry these replay keys and does not cover these causes: in these checks DescribeInstanceTypes DOES publish the ENA fields (the checks assert the published triple and get past that assert) — what is missing is the request validation itself.

Cause 1 of 4: RunInstances does not validate a per-interface EnaQueueCount against the instance type's published MaximumEnaQueueCountPerInterface.
AWS: Smithy models RunInstances.NetworkInterfaces[].EnaQueueCount (InstanceNetworkInterfaceSpecification member, doc: "The number of ENA queues to be created with the instance.") and declares no modeled errors (ec2Query common error envelope), so the refusal is recorded behavior only. Recorded: a DryRun=true launch whose single interface asks more ENA queues than card 0's published MaximumEnaQueueCountPerInterface is refused HTTP 400 InvalidParameterValue with the message "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <max>" — fixed text except <max>, which is card 0's MaximumEnaQueueCountPerInterface for the requested instance type (32 on m6idn.12xlarge, 16 on m6idn.4xlarge); a request at exactly <max> is answered DryRunOperation "Request would have succeeded, but DryRun flag is set."
Emulator: the over-limit dry run is accepted — it answers ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.') for 64 queues on m6idn.12xlarge and for 32 queues on m6idn.4xlarge.
Why: a client that relies on EC2 to reject an unsupported queue count gets a request validated as launchable here and refused on real AWS, so provisioning code and its negative tests pass against the emulator and break in production.
Fix: RunInstances request validation in the EC2 handler — reject before any instance/dry-run success path, using the instance type's published per-card MaximumEnaQueueCountPerInterface.
Traces: ec2.m6idn-12xlarge-ena-queue-count-above-thirty-two-rejected, ec2.m6idn-4xlarge-ena-queue-count-above-its-per-interface-maximum-rejected.

Cause 2 of 4: RunInstances does not validate the SUM of EnaQueueCount across the interfaces on one network card against that card's pool (MaximumEnaQueueCount).
AWS: recorded behavior only (same model note as cause 1). Four m6idn.4xlarge interfaces of 16 queues exactly fill card 0's published pool of 64 and are answered DryRunOperation; adding a fifth interface asking 1 more queue (sum 65) is refused HTTP 400 InvalidParameterValue "The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of <pool>" — fixed text except <pool>, card 0's published MaximumEnaQueueCount (64 for m6idn.4xlarge).
Emulator: the 65-queue request is accepted and answered ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.').
Why: the per-card pool is the limit that decides how many interfaces a launch can carry; accepting an overflow lets a client build a launch shape AWS will never run.
Fix: RunInstances request validation in the EC2 handler — sum EnaQueueCount per NetworkCardIndex and compare with the card's MaximumEnaQueueCount.
Traces: ec2.m6idn-4xlarge-ena-queue-sum-above-the-card-pool-rejected.

Cause 3 of 4: ModifyInstanceAttribute(InstanceType) accepts a change to a type whose per-interface ENA maximum is below the queue count an attached interface already holds.
AWS: Smithy models ModifyInstanceAttribute.InstanceType (AttributeValue) with no modeled errors, so this refusal is recorded behavior only. Recorded: a stopped instance whose device-index-0 interface holds 32 ENA queues cannot be changed to m6idn.xlarge; the call is refused HTTP 400 InvalidInstanceAttributeValue with "The ENA queue count for an interface on network card 0 would exceed the maximum allowed value of <max> for the new instance type" — fixed text except <max>, the new type's published MaximumEnaQueueCountPerInterface. The instance keeps its previous type and the interface keeps its queue count; after ModifyNetworkInterfaceAttribute resets the attachment to DefaultEnaQueueCount the same change succeeds.
Emulator: the change is accepted — ModifyInstanceAttribute answers HTTP 200 (empty body, content-length 195) instead of refusing.
Why: a client reading the refusal to decide it must reset queue counts before downsizing gets a silent success here, then an instance state AWS would never have produced.
Fix: ModifyInstanceAttribute's InstanceType path in the EC2 handler — cross-check every attached interface's EnaQueueCount against the new type's published per-interface maximum before mutating state.
Traces: ec2.instance-type-change-below-interface-ena-queue-count-rejected.

Cause 4 of 4: the m8i-flex.2xlarge ENA-queue refusal check never completes — the emulator does not settle it inside the check's 60s budget.
AWS: recorded behavior only — the same request-validation flow (describe the type, create VPC/subnet, dry-run launches at and above the per-interface maximum) completes well inside the budget on AWS, with the over-limit launch refused as in cause 1.
Emulator: the replay reports "the check timed out: its process outlived its 60s budget and was killed" — no response was ever asserted on. Hypothesis: one of the calls this ENA flow makes for m8i-flex.2xlarge (DescribeInstanceTypes / DescribeInstanceTypeOfferings / the dry-run RunInstances) never returns or never settles for this instance type.
Why: a client gets a hang instead of an answer; nothing in the flow can make progress.
Fix: the EC2 handler path this check exercises for m8i-flex.2xlarge (instance-type lookup and the RunInstances dry-run validation of cause 1) — it must answer rather than stall.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Replay report, service heading '### ec2' (none of these checks is marked ALREADY FILED or OWNED):

[mismatch] ec2.m6idn-12xlarge-ena-queue-count-above-thirty-two-rejected
  AssertionError: 64 queues answered 'DryRunOperation': 'Request would have succeeded, but DryRun flag is set.'
  expected: code 'InvalidParameterValue', message 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 32'

[mismatch] ec2.m6idn-4xlarge-ena-queue-count-above-its-per-interface-maximum-rejected
  AssertionError: a dry-run launch with EnaQueueCount=32 answered ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')
  expected: ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 16')

[mismatch] ec2.m6idn-4xlarge-ena-queue-sum-above-the-card-pool-rejected
  AssertionError: a dry-run launch with interface queues [16, 16, 16, 16, 1] (sum 65) answered ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')
  expected: ('InvalidParameterValue', 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of 64')

[mismatch] ec2.instance-type-change-below-interface-ena-queue-count-rejected
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  expected: ('InvalidInstanceAttributeValue', 'The ENA queue count for an interface on network card 0 would exceed the maximum allowed value of <new type max> for the new instance type')

[mismatch] ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

In causes 1-3 the emulator's DescribeInstanceTypes DOES publish the ENA triple the checks assert on (default / per-interface max / card pool), so only the validation of the request is missing.

## Steps to Reproduce
1. ec2 DescribeInstanceTypes InstanceTypes=[m6idn.4xlarge] -> card 0 publishes DefaultEnaQueueCountPerInterface=8, MaximumEnaQueueCountPerInterface=16, MaximumEnaQueueCount=64.
2. Create a VPC and a subnet in a zone that offers the type.
3. RunInstances DryRun=true, InstanceType=m6idn.4xlarge, NetworkInterfaces=[{DeviceIndex:0, SubnetId:<subnet>, EnaQueueCount:16}] -> DryRunOperation (correct), then EnaQueueCount:32 -> emulator answers DryRunOperation; AWS answers InvalidParameterValue 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 16'. Repeat with m6idn.12xlarge at 32 (accepted) and 64 (must be refused with maximum 32).
4. RunInstances DryRun=true, InstanceType=m6idn.4xlarge, NetworkInterfaces=[{DeviceIndex:0..3, EnaQueueCount:16}] -> DryRunOperation (correct); add {DeviceIndex:4, EnaQueueCount:1} (sum 65) -> emulator answers DryRunOperation; AWS answers InvalidParameterValue 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of 64'.
5. Launch a t3.micro, stop it, ModifyInstanceAttribute InstanceType=m6idn.16xlarge, then ModifyNetworkInterfaceAttribute Attachment={AttachmentId, EnaQueueCount:32}; now ModifyInstanceAttribute InstanceType=m6idn.xlarge -> emulator returns 200; AWS refuses with InvalidInstanceAttributeValue '... would exceed the maximum allowed value of <m6idn.xlarge per-interface max> for the new instance type', keeps the old type and the queue count, and accepts the change only after the attachment is reset with DefaultEnaQueueCount=true.
6. Replay ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected: the process is killed at 60s instead of completing.
