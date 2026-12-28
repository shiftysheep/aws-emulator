Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ec2mr-xrg-launch-into-unofferring-az-rejected-unsupported ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ec2mr-xrg-launch-into-unofferring-az-rejected-unsupported|run#9|AssertionError|assert len(unofferring) > 0, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# ec2: 2 net-new causes - instance-type offerings are uniform across every Availability Zone so an unofferring-AZ launch is never refused Unsupported, and the m8i-flex.2xlarge ENA-queue launch sequence never completes

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypeOfferings

## Description
Two distinct net-new root causes under the ec2 heading. Neither failing check is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 2: DescribeInstanceTypeOfferings with LocationType=availability-zone reports every zone of the region as offering the instance type, so the per-AZ offerings boundary does not exist in the emulator and RunInstances into an unofferring zone is never refused.
AWS: offerings are per Availability Zone, and DescribeAvailabilityZones and DescribeInstanceTypeOfferings(LocationType='availability-zone') legitimately disagree - a region can list a zone that does not offer a given type (the check uses us-east-1 and t3.micro for exactly that reason). A subnet in an unofferring zone is a legal subnet; only the launch is refused: RunInstances naming that subnet (or that zone) answers HTTP 400 with EC2 query error code 'Unsupported' and message "Your requested instance type (<instance-type>) is not supported in your requested Availability Zone (<zone-name>). Please retry your request by not specifying an Availability Zone or choosing <comma-separated list of the zones that DO offer it>." The fixed text is "Your requested instance type (" ... ") is not supported in your requested Availability Zone (" ... "). Please retry your request by not specifying an Availability Zone or choosing " ... "."; the variable parts are the instance type from the request, the target zone name from the request's subnet/placement, and the offered-zone list taken from the emulator's own offerings state. AWS does not silently relocate the launch. Smithy (com.amazonaws.ec2#AmazonEC2): DescribeInstanceTypeOfferings input carries LocationType (enum) and Filters, output InstanceTypeOfferings (ec2QueryName InstanceTypeOfferingSet, each entry with Location); RunInstances declares NO errors in the model (EC2's ec2Query error set is unmodelled), so the 'Unsupported' code and its sentence are recorded/documented behaviour.
Emulator: DescribeInstanceTypeOfferings(LocationType='availability-zone', Filters=[instance-type=t3.micro]) returns EVERY zone DescribeAvailabilityZones lists - ['us-east-1a','us-east-1b','us-east-1c','us-east-1d','us-east-1e','us-east-1f'] - so the set difference 'zones minus offered' is empty and no unofferring zone exists to launch into. The check cannot even reach its RunInstances leg: "AssertionError: every zone in 'us-east-1' [...] offers t3.micro, so this region no longer expresses the offerings boundary". The offerings table is modelled as the cross product of zones and types rather than as real per-zone data, and as a consequence the 'Unsupported' refusal on RunInstances is unreachable.
Why: a client that picks a subnet by reading DescribeInstanceTypeOfferings gets an answer that is true nowhere - every zone looks capable - and capacity-planning or AZ-selection logic built on that read places workloads into zones real AWS refuses. Worse, the negative path is invisible: a launch AWS refuses with Unsupported cannot be exercised at all, so client error handling for it is never tested.
Fix: the EC2 instance-type offerings state (per-zone offering data for LocationType availability-zone / availability-zone-id / region) and the RunInstances placement validation that must consult it and raise the 'Unsupported' refusal, in the DescribeInstanceTypeOfferings handler's state and the RunInstances handler's validation.
Traces: ec2.ec2mr-xrg-launch-into-unofferring-az-rejected-unsupported.

Cause 2 of 2: the m8i-flex.2xlarge ENA-queue launch sequence never completes - the emulator does not drive the check's calls to a terminal answer inside its budget.
AWS: an m8i-flex.2xlarge interface takes at most 4 ENA queues per interface (DescribeInstanceTypes reports NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface = 4). RunInstances with NetworkInterfaces[0].EnaQueueCount = 8 is refused HTTP 400 'InvalidParameterValue' with message "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>" (fixed text; the only variable part is the published maximum) and starts no instance, while the identical request at EnaQueueCount = 4 launches and the primary attachment reads back EnaQueueCount 4. Recorded behaviour only for the code and sentence - EC2 models no errors for RunInstances.
Emulator: the check never produces a verdict at all - "Error: the check timed out: its process outlived its 60s budget and was killed" - so no assertion was reached and no step attribution is produced. Hypothesis: the over-limit RunInstances is accepted rather than refused (the same unenforced per-interface ENA queue maximum reported by the open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md, which does NOT carry this check's replay key and therefore does not cover it), after which the check falls through to the polling legs (instance readability, termination) that never settle.
Why: the m8i-flex.2xlarge ENA-queue contract is ungradable - a client can neither observe the refusal above the per-interface maximum nor read the queue count back from a launch at the maximum, and the request simply hangs instead of answering either way.
Fix: the RunInstances ENA-queue validation for m8i-flex.2xlarge (per-interface maximum from the type's NetworkCards) and whichever launch/describe/terminate convergence the sequence stalls on in the instance state model; attribution should be re-established by replaying this check once the per-interface maximum is enforced.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Cause 1 - ec2.ec2mr-xrg-launch-into-unofferring-az-rejected-unsupported, verdict [mismatch]
  Expected: DescribeInstanceTypeOfferings(LocationType='availability-zone', Filters=[{instance-type: t3.micro}]) returns a PROPER subset of the zones DescribeAvailabilityZones lists, and RunInstances into a subnet in one of the remaining zones answers HTTP 400 'Unsupported' with "Your requested instance type (t3.micro) is not supported in your requested Availability Zone (<zone>). Please retry your request by not specifying an Availability Zone or choosing <offered zones, comma separated>." and launches nothing.
  Actual: AssertionError: every zone in 'us-east-1' ['us-east-1a', 'us-east-1b', 'us-east-1c', 'us-east-1d', 'us-east-1e', 'us-east-1f'] offers t3.micro, so this region no longer expresses the offerings boundary - the check needs a region where the two sets differ. The offered set equals the zone set, so the refusal leg is unreachable.

Cause 2 - ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected, verdict [mismatch]
  Expected: RunInstances with NetworkInterfaces[0].EnaQueueCount = 8 on m8i-flex.2xlarge -> ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4') with no instance left behind; the same request at 4 launches and the primary attachment reads EnaQueueCount 4.
  Actual: Error: the check timed out: its process outlived its 60s budget and was killed - no assertion reached, no refusal and no launch observed.

## Steps to Reproduce
Cause 1:
1. DescribeAvailabilityZones in us-east-1 and DescribeInstanceTypeOfferings(LocationType='availability-zone', Filters=[{Name: 'instance-type', Values: ['t3.micro']}]).
2. The emulator returns one offering per listed zone, so 'zones minus offered' is empty. Expected: at least one listed zone does not offer t3.micro.
3. CreateVpc + CreateSubnet in such a zone, then RunInstances(ImageId=<al2023 x86_64>, InstanceType='t3.micro', SubnetId=<that subnet>). Expected: HTTP 400 'Unsupported' with the sentence above and no instance; the emulator has no such zone to test and would accept the launch.
4. Re-replay ec2.ec2mr-xrg-launch-into-unofferring-az-rejected-unsupported.

Cause 2:
1. DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface (4).
2. RunInstances on m8i-flex.2xlarge with a single NetworkInterfaces entry carrying EnaQueueCount = 8. Expect 400 InvalidParameterValue naming the maximum; nothing is launched.
3. Repeat at EnaQueueCount = 4 and read the primary attachment's EnaQueueCount, then terminate.
4. Against the emulator the sequence never terminates inside the budget. Re-replay ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected to confirm the fix.
