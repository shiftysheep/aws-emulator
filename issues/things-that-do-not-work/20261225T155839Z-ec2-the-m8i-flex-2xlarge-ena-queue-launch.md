Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 590cd3142341111400f462dbb253e39c70f061c2

# ec2: the m8i-flex.2xlarge ENA-queue launch-at-the-limit scenario reaches no verdict — the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `590cd3142341111400f462dbb253e39c70f061c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Cause 1 of 1: the per-interface ENA-queue scenario for m8i-flex.2xlarge never completes — the emulator does not carry the launch-at-the-limit path to a readable instance inside the check's budget, so neither the over-limit refusal nor the read-back of EnaQueueCount on the primary attachment is ever graded.

  AWS:      recorded behavior only (the Smithy model constrains neither the ENA queue maxima nor the latency). Against AWS the scenario completes well inside the budget: DescribeInstanceTypes reports NetworkCards[0].MaximumEnaQueueCountPerInterface for the type; RunInstances with NetworkInterfaces[0].EnaQueueCount above that maximum is refused with code 'InvalidParameterValue' and the message 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>' (fixed text apart from <maximum>, which is the type's published per-interface maximum and the network card index, which comes from the request) and leaves no instance; a launch at exactly the maximum succeeds and DescribeInstances reports that EnaQueueCount on the primary interface's Attachment.
  Emulator: the check's process outlived its 60s budget and was killed, so no response was graded at all. The sibling checks of this family answer within the budget (they fail fast on the refusal assertion), so this one gets past the refusal step and then spends the rest of the budget on the at-the-limit RunInstances and the DescribeInstances poll for the primary attachment. Hypothesis: the at-the-limit launch is either not answered promptly or the launched instance never becomes readable with its primary interface Attachment, so the poll runs until the budget expires.
  Why:      a client gets no answer at all on this path: the operation it is waiting on never completes, so the ENA-queue limit is neither enforced nor readable and an automation that launches at the published maximum hangs instead of either succeeding or being refused.
  Fix:      the RunInstances handler and the instance/network-interface state it publishes to DescribeInstances — an accepted launch must become readable (primary interface Attachment carrying EnaQueueCount) promptly, and the over-limit launch must be refused rather than left outstanding.
  Traces:   ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected

Related but not covering it: the open ENA-queue issues (for example 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md and 20261223T050836Z-ec2-ena-queue-limits-unenforced-runinstances-accepts-per.md) carry checks that reached a graded mismatch; this check reached no verdict at all and is not listed by them.

## Evidence
Expected: the check completes — RunInstances with EnaQueueCount = 2 x MaximumEnaQueueCountPerInterface is refused with ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4'), no instance is left behind, and a launch with EnaQueueCount = 4 is readable through DescribeInstances with Attachment.EnaQueueCount = 4.
Actual: replay output 'Error: the check timed out: its process outlived its 60s budget and was killed' — no status, error code or body was produced for the graded steps.

## Steps to Reproduce
1. DescribeInstanceTypes for m8i-flex.2xlarge and read NetworkCards[0].MaximumEnaQueueCountPerInterface (4).
2. CreateSecurityGroup in the VPC.
3. Call RunInstances for m8i-flex.2xlarge with NetworkInterfaces[0] = {DeviceIndex 0, the subnet, the group, EnaQueueCount = 8} and observe the refusal.
4. Call RunInstances again with EnaQueueCount = 4 and poll DescribeInstances for the primary interface's Attachment.
5. Observe that the sequence does not finish inside the 60s check budget and the check is killed with nothing graded.
