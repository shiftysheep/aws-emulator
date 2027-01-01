Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once ec2.nat-cost-allocation-policy-dimension-value-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once|_refusal#24|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ec2.nat-cost-allocation-policy-dimension-value-rejected|run#4|AssertionError|assert message in _dimension_messages(bad), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: c78b536f512804cf03f4f312e3c5796fabcc5c10

# ec2: 3 net-new causes — DescribeFleets accepts FleetIds with MaxResults, the NAT flex-cost dimension refusal is reworded, and the m8i-flex.2xlarge ENA-queue launch never answers

> _Note: this issue was identified against the code base at commit `c78b536f512804cf03f4f312e3c5796fabcc5c10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFleets, CreateNetworkingFlexCostAllocationPolicy, RunInstances

## Description
Three independent root causes in the EC2 emulator, each grounded in one failing behavioral check that no open issue carries and that is not blocked by an unimplemented scaffold stub. All three are in the `ec2` service, which is bootstrapped.

=== Cause 1 of 4 is not used; there are exactly 3 causes. ===

Cause 1 of 3: DescribeFleets accepts FleetIds and MaxResults together instead of refusing the combination.
Failing check ids: ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once
  AWS:      Smithy (com.amazonaws.ec2#DescribeFleets): input carries both `FleetIds` (list, xmlName `FleetId`) and `MaxResults` (integer), and the operation is @paginated with pageSize=MaxResults; the model declares no modelled error for the pair, so this is recorded behavior only. The recording shows AWS refusing the request with HTTP 400, error code `InvalidParameterCombination` and the message `Parameter: FleetId and Parameter: MaxResults can not be specified together.` — that message is entirely fixed text for this error class: it has no variable part taken from the request or from state (note AWS words it with the singular wire name `FleetId`, not `FleetIds`).
  Emulator: the same call is answered HTTP 200 with a `Fleets` list holding one fleet and a `NextToken`, i.e. the id list is silently paginated instead of refused.
  Why:      a client that asks for a known set of fleets by id and also passes a page size gets a truncated answer it believes is complete; nothing tells it that the two parameters are mutually exclusive, so the fleets it did not receive look deleted. Error-handling paths that branch on `InvalidParameterCombination` never run.
  Fix:      request validation in the DescribeFleets handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_fleets.rs): refuse before listing when `FleetIds` is non-empty and `MaxResults` is present.
  Traces:   ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once — the same ids without MaxResults do read back correctly, so only the combination is at fault.

Cause 2 of 3: CreateNetworkingFlexCostAllocationPolicy refuses an invalid NAT dimension with the emulator's own wording instead of AWS's message.
Failing check ids: ec2.nat-cost-allocation-policy-dimension-value-rejected
  AWS:      Smithy (com.amazonaws.ec2#NatFlexCostAllocationPolicyDocument): member `Dimensions` is required, @length min 1 max 2, documented as "The cost dimensions to report. This parameter is required. Valid values are data-transfer and data-processing." The model names no error for a bad value, so the status/code/message come from the recording: HTTP 400, error code `InvalidParameterValue`, message `Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: Invalid dimension for NAT: '<dimension>'. Allowed: [data-transfer, data-processing]`. Fixed text: `Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: Invalid dimension for NAT: '`, then `'. Allowed: [`, then the two allowed dimensions (AWS may emit them in either order), then `]`. The only variable part is `<dimension>` — the offending value copied verbatim from the request's NatFcaPolicyDocument.Dimensions, single-quoted. The comparison is case-sensitive: a correctly-spelled but miscased value such as `Data-Processing` is refused by the same rule, with that exact string echoed back.
  Emulator: the status and the error code are right, but the message is reworded: `Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: dimensions data-storage is not valid for network resource type natgw. Valid values are data-transfer, data-processing`. The reason clause differs in every part — `dimensions <value> is not valid for network resource type natgw` instead of `Invalid dimension for NAT: '<value>'`, the offending value is not quoted, the resource type is spliced in where AWS writes `for NAT`, and the allowed set is rendered `Valid values are a, b` instead of `Allowed: [a, b]`.
  Why:      an operator or a client reading the refusal gets text no AWS runbook, log parser or support article matches; harnesses that assert on the documented reason clause pass against AWS and fail here, and tooling that extracts the allowed set from the `[...]` list finds nothing to parse.
  Fix:      the error construction in CreateNetworkingFlexCostAllocationPolicy's validation of NatFcaPolicyDocument.Dimensions (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_networking_flex_cost_allocation_policy.rs) — emit AWS's reason template rather than a locally-composed sentence. Open issue 20261225T113819Z-ec2-5-net-new-causes-flex-cost-allocation.md covers other flex-cost-allocation refusal codes and messages but does not carry this check's replay key, so it does not cover this dimension refusal.
  Traces:   ec2.nat-cost-allocation-policy-dimension-value-rejected — both `data-storage` and the miscased `Data-Processing` take the emulator's wording.

Cause 3 of 3: the m8i-flex.2xlarge ENA-queue launch sequence never produces an answer — the check is killed at its 60s budget.
Failing check ids: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  AWS:      recorded behavior only for the timing; the behavioral contract is that DescribeInstanceTypes reports `NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface = 4` for m8i-flex.2xlarge, that RunInstances with `NetworkInterfaces[0].EnaQueueCount` at twice that maximum is refused HTTP 400 `InvalidParameterValue` with the message `The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4` — fixed text apart from the network-card index and the maximum, both taken from the request and from the type's published card limits — and that a launch at exactly the maximum succeeds and reads the same EnaQueueCount back on the primary attachment, each call answering promptly.
  Emulator: the check's process outlived its 60s budget and was killed; it never reached a verdict. The sequence it drives is DescribeInstanceTypeOfferings, DescribeInstanceTypes, CreateSecurityGroup, the refused RunInstances, the at-limit RunInstances, then DescribeInstances polled until the primary attachment is readable. Hypothesis: the at-limit launch never becomes readable through DescribeInstances, so the instance-readable poll spins until the budget expires; the emulator serves no terminal answer either way.
  Why:      a client blocks indefinitely on a launch that AWS answers in seconds — there is no error to retry on and no success to proceed from, so an automated flow hangs rather than failing fast.
  Fix:      the RunInstances handler and the instance read-back it feeds (services/service-com-amazonaws-ec2-amazonec2/src/ops/run_instances.rs and the instance state it writes, read by describe_instances.rs), including the per-interface ENA-queue validation for m8i-flex types. Open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md carries the sibling ENA-queue checks but not this one's replay key.
  Traces:   ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected

## Evidence
Cause 1 — DescribeFleets(FleetIds=[3 own fleet ids], MaxResults=1):
  Expected: HTTP 400, Error.Code=InvalidParameterCombination, Error.Message="Parameter: FleetId and Parameter: MaxResults can not be specified together."
  Actual:   HTTP 200 with {'NextToken': '<token>', 'Fleets': [ one fleet ]} — one of the three requested fleets, plus a continuation token. The identical call without MaxResults returns all three, so the ids themselves resolve.
  Replay assertion: "the call was expected to be refused but returned {...'Fleets': [...], 'ResponseMetadata': {'HTTPStatusCode': 200 ...}}".

Cause 2 — CreateNetworkingFlexCostAllocationPolicy(NetworkResourceType='natgw', NatFcaPolicyDocument={'ReportingGranularity': ['vpc'], 'Dimensions': ['data-storage']}):
  Expected: HTTP 400, Error.Code=InvalidParameterValue, Error.Message="Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: Invalid dimension for NAT: 'data-storage'. Allowed: [data-transfer, data-processing]" (the two allowed dimensions may appear in either order; 'data-storage' is the request's own value).
  Actual:   HTTP 400, Error.Code=InvalidParameterValue (correct), Error.Message="Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: dimensions data-storage is not valid for network resource type natgw. Valid values are data-transfer, data-processing".
  The same divergence applies to the miscased value 'Data-Processing'.

Cause 3 — the m8i-flex.2xlarge ENA-queue check:
  Expected: RunInstances with EnaQueueCount=8 refused HTTP 400 InvalidParameterValue "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4" and no instance left behind; RunInstances with EnaQueueCount=4 launching an instance whose primary attachment reads EnaQueueCount=4 — all within seconds.
  Actual:   "the check timed out: its process outlived its 60s budget and was killed" — no terminal response was ever produced for the sequence.

## Steps to Reproduce
Cause 1:
1. CreateLaunchTemplate with a valid Amazon Linux 2023 x86_64 ImageId and InstanceType t3.micro.
2. CreateFleet three times with Type='maintain', ValidFrom two days ahead, TargetCapacitySpecification {TotalTargetCapacity: 0, DefaultTargetCapacityType: 'on-demand'} and the template above; collect the three FleetIds.
3. Call DescribeFleets(FleetIds=[those three ids], MaxResults=1).
4. Observe HTTP 200 with one fleet and a NextToken; AWS answers 400 InvalidParameterCombination "Parameter: FleetId and Parameter: MaxResults can not be specified together."

Cause 2:
1. Call CreateNetworkingFlexCostAllocationPolicy(NetworkResourceType='natgw', NatFcaPolicyDocument={'ReportingGranularity': ['vpc'], 'Dimensions': ['data-storage']}, Description=<any>).
2. Read Error.Message from the 400 response and compare with "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: Invalid dimension for NAT: 'data-storage'. Allowed: [data-transfer, data-processing]".
3. Repeat with Dimensions=['Data-Processing'] — the miscased spelling must be refused by the same template with 'Data-Processing' echoed back.

Cause 3:
1. DescribeInstanceTypeOfferings for instance-type m8i-flex.2xlarge; pick a subnet in an offered zone.
2. DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface — expect 4.
3. CreateSecurityGroup in the subnet's VPC.
4. RunInstances with NetworkInterfaces[0] = {DeviceIndex: 0, SubnetId: <subnet>, Groups: [<group>], EnaQueueCount: 8} — expect the 400 InvalidParameterValue refusal and no instance created.
5. RunInstances with EnaQueueCount: 4 — expect a launch, then DescribeInstances until the primary attachment is readable and reports EnaQueueCount 4.
6. Observe that the sequence never completes inside a 60s budget.
