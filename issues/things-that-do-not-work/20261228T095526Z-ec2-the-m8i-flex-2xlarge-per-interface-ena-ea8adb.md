Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: a0fdc479953f2b6d341c73eebb74c85f99153116

# ec2: the m8i-flex.2xlarge per-interface ENA-queue launch/read-back sequence still reaches no verdict — the check is killed at its 60 s process budget

> _Note: this issue was identified against the code base at commit `a0fdc479953f2b6d341c73eebb74c85f99153116`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
One net-new root cause under the suite's `### ec2` heading, grounded in the single failing check listed in trace_ids. That check was the ONLY failure in the whole replay that the report marked neither 'ALREADY FILED' nor 'OWNED by' — every other ENA-queue failure under this heading is owned (mostly by 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md, whose checks fail fast with KeyError 'MaximumEnaQueueCountPerInterface' rather than hanging). Several open issues describe the same symptom for the same instance type but do NOT carry this check's replay key, so a fixer closing them would never re-run it: 20261227T201238Z-ec2-the-m8i-flex-2xlarge-per-interface-ena-queue.md, 20261226T052852Z-ec2-the-m8i-flex-2xlarge-per-interface-ena.md, 20261225T155839Z-ec2-the-m8i-flex-2xlarge-ena-queue-launch.md, 20261223T125832Z-ec2-the-m8i-flex-2xlarge-flexible-ena-queue.md, and the bundled mentions in 20261223T192355Z, 20261224T042629Z, 20261225T004945Z, 20261225T212835Z, 20261226T043557Z, 20261226T211341Z and 20261228T084014Z. This issue is filed because the failure survived the report's own skip markers; it is the same defect class those issues name.

Cause 1 of 1: the m8i-flex.2xlarge ENA-queue refusal + launch-at-the-limit + read-back sequence never completes, so the emulator produces no answer at all for it. Failing check id: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

AWS:      Smithy (com-amazonaws-ec2-amazonec2): DescribeInstanceTypes reports NetworkInfo.NetworkCards[] as NetworkCardInfo, which carries MaximumEnaQueueCountPerInterface ('The maximum number of the ENA queues for each interface'), MaximumEnaQueueCount and DefaultEnaQueueCountPerInterface; RunInstances takes NetworkInterfaces[] of InstanceNetworkInterfaceSpecification, whose member EnaQueueCount is 'The number of ENA queues to be created with the instance'. All of DescribeInstanceTypeOfferings, DescribeInstanceTypes, CreateSecurityGroup, RunInstances and DescribeInstances are synchronous control-plane operations that AWS answers in ordinary request/response latency. AWS's behavior for the sequence: an interface request above the type's published per-interface maximum is refused 400 InvalidParameterValue with the message 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>' — fixed text, with <maximum> taken from that type's published NetworkCards[0].MaximumEnaQueueCountPerInterface and the card index taken from the request — and leaves no instance behind; a launch at exactly that maximum succeeds and the primary interface's Attachment.EnaQueueCount reads back the launched count. Recorded behavior only for the wall clock: the suite records this whole sequence completing and grading well inside one minute.

Emulator: nothing is answered. The check's process outlived its 60 s budget and was killed — 'Error: the check timed out: its process outlived its 60s budget and was killed' — with no refusal, no launch and no read-back graded. Hypothesis (neither the model nor the recording states which call stalls): one of DescribeInstanceTypes/DescribeInstanceTypeOfferings for m8i-flex.2xlarge, CreateSecurityGroup, RunInstances carrying NetworkInterfaces[].EnaQueueCount, or the bounded DescribeInstances poll for the primary attachment does not return, or the launched instance never becomes readable so the poll consumes the whole budget.

Why:      a client on this path gets no response rather than a wrong one. Any caller that launches an m8i-flex instance with an explicit EnaQueueCount, or that reads the type's ENA-queue limits before launching, hangs; a hang is indistinguishable from an outage to retry logic and is strictly worse than a wrong value or a wrong refusal.

Fix:      the RunInstances handler and the instance/network-interface state it writes, together with the DescribeInstanceTypes ENA-queue catalog lookup for m8i-flex sizes and the DescribeInstances read path for attachment EnaQueueCount — whichever of them fails to return must answer within normal request latency so the sequence grades instead of being killed.

Traces:   ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected (the only unowned failing check in this replay).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2451/3271 passed (74.9%); mismatched 663, errored 157; the `ec2` heading scored 1499/2004 (75%). 785 of the 820 listed failures were marked ALREADY FILED or OWNED and were skipped; this check is the one that was not.

ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected [mismatch]:
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the sequence completes and grades — DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) reports NetworkCards[0].MaximumEnaQueueCountPerInterface (the check asserts the published value 4); RunInstances with NetworkInterfaces[0].EnaQueueCount = 2x that maximum is refused 400 InvalidParameterValue, message 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>' (fixed text; <maximum> is the type's published per-interface maximum and the card index comes from the request), and no instance is left behind; RunInstances with EnaQueueCount = <maximum> returns 200 and the primary interface's Attachment.EnaQueueCount reads back <maximum>.
Actual (emulator): no status, no error code and no body for any step — the process is killed at the 60 s budget with nothing graded. The 60 s budget and the instance type are properties of the check, not per-run values; no host, port, id or timestamp is part of this requirement.

Sibling ENA-queue checks under the same heading do answer, but wrongly (KeyError 'MaximumEnaQueueCountPerInterface' — DescribeInstanceTypes omits the ENA-queue fields), which is the already-filed cause 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md; this check's distinct observable is that it never answers at all.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running exactly the check id in trace_ids: it must grade (pass or mismatch) rather than be killed at its budget.
2. Minimal repro, timing each call: DescribeInstanceTypeOfferings(LocationType='availability-zone', Filters=[{'Name':'instance-type','Values':['m8i-flex.2xlarge']}]) and DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) — each must answer promptly, and NetworkCards[0] must carry MaximumEnaQueueCountPerInterface.
3. CreateSecurityGroup in a VPC with a subnet in an offering zone, then RunInstances(ImageId=<AL2023 x86_64 AMI>, InstanceType='m8i-flex.2xlarge', MinCount=1, MaxCount=1, NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'Groups':[<sg>],'EnaQueueCount': 2*<maximum>}]) — AWS refuses 400 InvalidParameterValue immediately with the message above and starts no instance (verify with DescribeInstances filtered on the request's tag).
4. Repeat step 3 with EnaQueueCount = <maximum> — AWS returns 200, and DescribeInstances(InstanceIds=[<id>]) reports the primary interface's Attachment.EnaQueueCount = <maximum> within seconds.
5. Any call in steps 2-4 that does not return, or an instance that never becomes readable through DescribeInstances, is the defect.
