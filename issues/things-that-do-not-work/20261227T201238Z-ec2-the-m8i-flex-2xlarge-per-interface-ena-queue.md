Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: c6907a0c85de63b6e875b376a29c8575a663d7f2

# The m8i-flex.2xlarge per-interface ENA-queue launch sequence never completes — the check is killed at its 60 s budget with no verdict

> _Note: this issue was identified against the code base at commit `c6907a0c85de63b6e875b376a29c8575a663d7f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
One net-new root cause under the suite's `### ec2` heading, grounded in the single failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED (every other ENA-queue check under this heading is OWNED by 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md; this one fails in a different way — it never produces a verdict at all — so that issue's replay key does not carry it).

Cause 1 of 1: the m8i-flex.2xlarge ENA-queue launch/read-back sequence does not complete inside the check's 60 s process budget, so the emulator serves no answer at all for this operation sequence.

AWS:      Smithy (ec2-2016-11-15): RunInstances takes NetworkInterfaces[].EnaQueueCount and DescribeInstanceTypes reports NetworkInfo.NetworkCards[].MaximumEnaQueueCountPerInterface; DescribeInstanceTypes, DescribeInstanceTypeOfferings, CreateSecurityGroup, RunInstances and DescribeInstances are all synchronous control-plane calls that answer in the ordinary request/response time of the API — AWS answers each of them promptly and the whole sequence (read the published per-interface maximum, refuse 2x the maximum with InvalidParameterValue 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>', then launch at the maximum and read EnaQueueCount back off the primary attachment) completes well inside a one-minute budget. Recorded behavior only for the overall wall-clock: the suite records this check completing and grading.

Emulator: the check's process outlived its 60 s budget and was killed — 'Error: the check timed out: its process outlived its 60s budget and was killed'. No refusal, no launch and no read-back was graded, so the emulator produced no observable answer for this sequence. Hypothesis: one of the calls in the sequence (DescribeInstanceTypes/DescribeInstanceTypeOfferings for m8i-flex.2xlarge, CreateSecurityGroup, RunInstances with NetworkInterfaces[].EnaQueueCount, or the DescribeInstances poll for the primary attachment) blocks instead of answering, or the instance never becomes readable so the check's bounded poll consumes the whole budget; neither the model nor the recording states which.

Why:      a client gets no response at all on this path rather than a wrong one — every caller that launches an m8i-flex.2xlarge with an explicit EnaQueueCount, or that reads the type's ENA-queue limits before launching, hangs instead of being served or refused. A hang is strictly worse than a wrong value: timeouts and retries cannot distinguish it from an outage.

Fix:      the RunInstances handler and the instance/network-interface state it writes, together with the DescribeInstanceTypes ENA-queue catalog lookup for m8i-flex sizes — whichever of them does not return must answer within normal request latency so the sequence grades instead of timing out.

Traces:   ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2448/3271 passed (74.8%); `ec2` scored 1496/2004 (75%).

ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected [mismatch]:
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the sequence completes and grades — DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) reports NetworkCards[0].MaximumEnaQueueCountPerInterface = 4; RunInstances with NetworkInterfaces[0].EnaQueueCount = 8 is refused 400 InvalidParameterValue with message 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4' (fixed text with the maximum, 4, taken from the type's published per-interface maximum) and leaves no instance behind; RunInstances with EnaQueueCount = 4 succeeds and the primary attachment reads EnaQueueCount 4.
Actual (emulator): nothing is answered — the process is killed at the 60 s budget before any of the above is graded. The 60 s budget and the instance type are properties of the check, not per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids; it must grade rather than be killed at the budget.
2. Minimal repro, timing each call: DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) and DescribeInstanceTypeOfferings(LocationType='availability-zone', Filters=[{'Name':'instance-type','Values':['m8i-flex.2xlarge']}]) — each must answer promptly.
3. CreateSecurityGroup in the check's VPC, then RunInstances(ImageId=<AL2023 x86_64>, InstanceType='m8i-flex.2xlarge', MinCount=1, MaxCount=1, NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'Groups':[<sg>],'EnaQueueCount':8}]) — AWS refuses 400 InvalidParameterValue immediately.
4. Repeat step 3 with EnaQueueCount=4 — AWS returns 200 and DescribeInstances(InstanceIds=[<id>]) reports the primary interface's Attachment.EnaQueueCount = 4 within seconds.
5. Any call in steps 2-4 that does not return is the defect.
