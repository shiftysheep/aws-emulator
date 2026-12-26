Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-networking-fca-policy-invalid-cidr-range-refused
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-networking-fca-policy-invalid-cidr-range-refused ec2-fca-instance-policy-cidr-prefix-count-bound ec2-fca-instance-policy-cidr-range-embedded-ipv4-refused ec2-fca-policy-cidr-label-charset ec2-fca-policy-cidr-label-length ec2-fca-policy-cidr-prefix-count-bound ec2-fca-policy-cidr-range-length-bounds ec2-flex-cost-allocation-cidr-label-length-bound ec2-flex-cost-allocation-instance-policy-dimensions-count ec2-networking-flex-cost-allocation-cidr-label-pattern ec2-networking-flex-cost-allocation-policy-cidr-prefix-count-bounds ec2-networking-flex-cost-allocation-policy-client-token-replay ec2-catalog-describe-instance-types-c9gd-m5zn ec2-flex-cost-allocation-policy-versions-follow-document-changes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|4xx->2xx|$.Response
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|4xx->2xx|status
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].networkInfo.networkCards.item[*].baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].networkInfo.networkCards.item[*].defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].networkInfo.networkCards.item[*].maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].networkInfo.networkCards.item[*].networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].networkInfo.networkCards.item[*].peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].networkInfo.networkCards.item[*].baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].networkInfo.networkCards.item[*].defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].networkInfo.networkCards.item[*].maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].networkInfo.networkCards.item[*].networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].networkInfo.networkCards.item[*].peakBandwidthInGbps
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.pcxFcaPolicyDocument.CidrRangeSpecifications.Prefixes.item.CidrRange
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.natFcaPolicyDocument.CidrRangeSpecifications.Prefixes.item.CidrRange
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.description
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.instanceFcaPolicyDocument.ReportingGranularity.item
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.latestVersion
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.showBackEnabled
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.policyCreatedAt
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.updatedAt
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->2xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.versionExpectedEffectiveAt
Issue-Related: 20261219T040114Z-ec2-describeinstancetypes-c8id-g7e-and-r7i-rows-omit.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1631f22504b6571ae0f5d747e4d5fd3e7f772814

# ec2: 6 net-new causes - flex-cost-allocation policy read-back diverges and the g7e instance-type catalog is wrong

> _Note: this issue was identified against the code base at commit `1631f22504b6571ae0f5d747e4d5fd3e7f772814`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkingFlexCostAllocationPolicies

## Description
Six net-new causes in the EC2 emulator, all on read paths: DescribeNetworkingFlexCostAllocationPolicies does not honour deletion, does not reflect updates, re-serializes the CIDR ranges and timestamps it stores outside AWS's shape; and the static instance-type catalog carries wrong hardware facts for the g7e family. All six were reported by the wire replay with no owning issue and no stub.

Cause 1 of 6: a deleted/unknown flex-cost-allocation policy id is served as a success instead of being refused.
AWS: recorded behavior only - Smithy: DescribeNetworkingFlexCostAllocationPolicies declares no modeled errors (errors: []), so the EC2 query fault is carried in $.Response.Errors.Error; its input member FcaPolicyIds targets FlexCostAllocationPolicyIdSet whose member is FlexCostAllocationPolicyId (@length 22, @pattern ^fcap-[a-f0-9]{17}$). The recorded response for a policy id that does not exist (because it was deleted, or was never created) is HTTP 400 with Code 'InvalidFlexCostAllocationPolicyID.NotFound' and Message "The flex-cost-allocation-policy ID '<fcaPolicyId>' does not exist". Fixed text of that message: "The flex-cost-allocation-policy ID '" ... "' does not exist"; the only variable part is the FcaPolicyId taken from the request (any id matching the modeled pattern), never the recording's literal fcap-08d4f6b6d8eb8abb3.
Emulator: answers HTTP 200 and emits no $.Response element at all - the absent policy reads back as if it still existed.
Why: delete is unobservable and a bogus id resolves, so a client cannot confirm teardown, cannot distinguish 'no such policy' from 'policy with no data', and its not-found handling (retry, recreate, stop) never fires. 12 fixtures hit this one cluster.
Fix: the DescribeNetworkingFlexCostAllocationPolicies handler - look each requested FcaPolicyId up in the flex-cost-allocation-policy state and raise InvalidFlexCostAllocationPolicyID.NotFound (HTTP 400) when it is absent or deleted, instead of returning an empty success.
Traces: ec2-create-networking-fca-policy-invalid-cidr-range-refused#task#6 (12 fixtures in cluster, incl. ec2-fca-policy-cidr-label-charset#task#6, ec2-networking-flex-cost-allocation-policy-client-token-replay#task#6).

Cause 2 of 6: an IPv6 CidrRange is re-serialized in fully expanded form instead of being echoed as stored (pcxFcaPolicyDocument).
AWS: Smithy: FlexCostAllocationCidrMapping.CidrRange targets FlexCostAllocationCidrMappingCidrRangeString (@required, @length min 1 max 43); the mapping hangs off FlexCostAllocationCidrRangeSpecifications.Prefixes on PcxFlexCostAllocationPolicyDocument. AWS stores and returns the CIDR string the policy document was created with, in its canonical compressed IPv6 form (recorded: the request's '2001:db8::/128' reads back unchanged).
Emulator: returns the address expanded to all eight 16-bit groups with leading zeros - '2001:0db8:0000:0000:0000:0000:0000:0000/128' - i.e. it parses the CIDR into an address type and re-prints it without RFC 5952 compression.
Why: read-after-write no longer matches: a client that compares the policy document it submitted with the one it reads back sees every IPv6 prefix as changed and loops on a no-op update; the expanded form also consumes up to 43 characters, so a round-tripped document can breach the @length max 43 that the compressed form satisfied.
Fix: the DescribeNetworkingFlexCostAllocationPolicies serializer (or the policy-document state) - store and echo CidrRange as the submitted string, or re-print IPv6 addresses in compressed canonical form.
Traces: ec2-create-networking-fca-policy-invalid-cidr-range-refused#task#4.

Cause 3 of 6: the same CidrRange expansion on the NAT-gateway policy document.
AWS: Smithy: NatFlexCostAllocationPolicyDocument.CidrRangeSpecifications -> Prefixes -> FlexCostAllocationCidrMapping.CidrRange, same @length max 43 string; AWS echoes the compressed IPv6 CIDR as submitted.
Emulator: natFcaPolicyDocument.CidrRangeSpecifications.Prefixes.item.CidrRange comes back fully expanded, exactly as in Cause 2 - confirming the defect is in the shared CIDR rendering rather than in one document variant.
Why: same as Cause 2, for natgw policies.
Fix: the same CIDR rendering path, applied to all three document variants (nat/instance/pcx) in the DescribeNetworkingFlexCostAllocationPolicies serializer.
Traces: ec2-fca-policy-cidr-range-length-bounds#task#3.

Cause 4 of 6: policy updates are not reflected in the policy description read back.
AWS: Smithy: FlexCostAllocationPolicyDescription carries Description (xmlName 'description'), LatestVersion (xmlName 'latestVersion', FlexCostAllocationPolicyVersionNumber, @range min 1), ShowBackEnabled (xmlName 'showBackEnabled', boolean) and InstanceFcaPolicyDocument.ReportingGranularity (FlexCostAllocationReportingGranularityList, @length 1..1, enum values eni|ec2|subnet|vpc|account|peering-id|cidr). After the policy is renamed, its show-back flag toggled and its document's reporting granularity changed, the describe call reports the CURRENT values and a LatestVersion incremented once per document change (recorded: description '<name>-renamed', granularity 'subnet', latestVersion '3', showBackEnabled 'false').
Emulator: keeps serving the creation-time projection - the original description, granularity 'vpc', latestVersion '1' and showBackEnabled 'true' - so none of the three modifications reached the row describe reads.
Why: read-after-write is broken for the whole resource: a client that applies a policy change and then describes it to confirm sees the old policy, concludes the update was lost, and either retries forever or reports drift that does not exist; latestVersion stuck at 1 also makes version pinning and rollback impossible.
Fix: the flex-cost-allocation-policy state - have the modify path update the stored policy (description, show-back flag, document) and bump the version counter, so the describe projection reads the current revision. The open issue 20261224T112456Z-ec2-networking-flex-cost-allocation-policy-versions-do covers the same stale state as seen through GetNetworkingFlexCostAllocationPolicyVersions; it does NOT carry this describe-path replay key, so this cause is filed here and must be closed on its own trace.
Traces: ec2-flex-cost-allocation-policy-versions-follow-document-changes#task#5.

Cause 5 of 6: describe-path DateTime members are serialized with microsecond precision, outside AWS's timestamp shape.
AWS: Smithy: FlexCostAllocationPolicyDescription.PolicyCreatedAt, .UpdatedAt and .VersionExpectedEffectiveAt all target com.amazonaws.ec2#DateTime (type timestamp), which the EC2 query protocol renders as ISO-8601 UTC with at most millisecond precision (YYYY-MM-DDTHH:MM:SS.sssZ or YYYY-MM-DDTHH:MM:SSZ). The recorded step asserts the SHAPE of these three members, not their value.
Emulator: emits six-digit sub-second precision (e.g. a '...T18:45:32.223102Z' form), so all three members fail the shape assertion; versionExpectedEffectiveAt is additionally minted as policyCreatedAt plus a fixed half second rather than an effective-at instant.
Why: SDK and client date parsers written against AWS's millisecond ISO-8601 shape mis-parse or reject a microsecond timestamp, and an expected-effective-at that is always createdAt+500ms tells a client nothing about when the policy version takes effect. The divergence is in the timestamp FORMAT, not in any single run's clock value.
Fix: the DescribeNetworkingFlexCostAllocationPolicies serializer - render DateTime members at AWS's millisecond ISO-8601 precision, and derive versionExpectedEffectiveAt from the version's effective time.
Traces: ec2-networking-flex-cost-allocation-cidr-label-pattern#task#4.

Cause 6 of 6: the instance-type catalog reports wrong hardware facts for the g7e family.
AWS: Smithy: DescribeInstanceTypes returns InstanceTypeInfo per type, whose NetworkInfo.NetworkCards -> NetworkCardInfo carries BaselineBandwidthInGbps ('The baseline network performance of the network card, in Gbps'), PeakBandwidthInGbps, NetworkPerformance, MaximumNetworkInterfaces and DefaultEnaQueueCountPerInterface ('The default number of the ENA queues for each interface'), alongside EbsInfo.EbsOptimizedInfo (baseline/maximum Bandwidth-Iops-Throughput), InstanceStorageInfo (disk count/sizeInGB/totalSizeInGB), MemoryInfo.SizeInMiB, ProcessorInfo.SustainedClockSpeedInGhz and VCpuInfo.ValidCores. The catalog values themselves are recorded behavior only: AWS reports one fixed, self-consistent fact sheet per instance type, and the per-size values scale with the size (bandwidth/IOPS/clock/core list), so a client can compare sizes within a family.
Emulator: serves a different fact sheet for every g7e size - e.g. network card baseline/peak bandwidth and networkPerformance reported one tier low, EBS baseline/maximum bandwidth, IOPS and throughput one tier low, sustainedClockSpeedInGhz reported as a different clock than the recorded one, and memory, instance-store disk count/size, maximumNetworkInterfaces, defaultEnaQueueCountPerInterface and the whole validCores list wrong across g7e.2xlarge/4xlarge/8xlarge/12xlarge/24xlarge/48xlarge (HTTP 200 both sides).
Why: DescribeInstanceTypes is the authority clients use for capacity planning, attribute-based instance selection and ENA-queue/network-card sizing; wrong bandwidth, core lists and ENA queue defaults make a client pick the wrong size, compute wrong per-interface queue budgets, and get refusals or silent under-provisioning that it cannot explain. It also feeds the emulator's own ENA-queue limit checks, so the catalog error propagates into launch-path validation.
Fix: the EC2 instance-type catalog data that DescribeInstanceTypes reads - correct the g7e entries so each size's network-card, EBS-optimized, instance-store, memory, processor and vCPU facts match the recorded fact sheet and scale consistently across the family.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#14.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 7335 steps, 1181 mismatched, 559 divergence clusters - every cluster service=ec2). The six clusters below carry no owned_by and no stub_path.

Cause 1 - fixture ec2-create-networking-fca-policy-invalid-cidr-range-refused step task#6, DescribeNetworkingFlexCostAllocationPolicies: status expected 400, got 200; $.Response missing (expected {'Errors': {'Error': {'Code': 'InvalidFlexCostAllocationPolicyID.NotFound', 'Message': "The flex-cost-allocation-policy ID '<fcap-id>' does not exist"}}, 'RequestID': <shaped>}, got None). 12 fixtures in the cluster.

Cause 2 - fixture ec2-create-networking-fca-policy-invalid-cidr-range-refused step task#4: $.DescribeNetworkingFlexCostAllocationPoliciesResponse.flexCostAllocationPolicies.item.pcxFcaPolicyDocument.CidrRangeSpecifications.Prefixes.item.CidrRange expected the compressed IPv6 CIDR ('2001:db8::/128'), got the fully expanded form ('2001:0db8:0000:0000:0000:0000:0000:0000/128'). HTTP 200 both sides.

Cause 3 - fixture ec2-fca-policy-cidr-range-length-bounds step task#3: same mismatch on ...item.natFcaPolicyDocument.CidrRangeSpecifications.Prefixes.item.CidrRange.

Cause 4 - fixture ec2-flex-cost-allocation-policy-versions-follow-document-changes step task#5: ...item.description expected the renamed description, got the original; ...item.instanceFcaPolicyDocument.ReportingGranularity.item expected 'subnet', got 'vpc'; ...item.latestVersion expected '3', got '1'; ...item.showBackEnabled expected 'false', got 'true'. HTTP 200 both sides.

Cause 5 - fixture ec2-networking-flex-cost-allocation-cidr-label-pattern step task#4: ...item.policyCreatedAt, ...item.updatedAt and ...item.versionExpectedEffectiveAt all failed the shape assertion (expected '<shaped-not-asserted>'); the emulator emitted microsecond-precision ISO-8601 values, with versionExpectedEffectiveAt exactly 500 ms after policyCreatedAt.

Cause 6 - fixture ec2-catalog-describe-instance-types-c9gd-m5zn step task#14, DescribeInstanceTypes (HTTP 200 both sides): e.g. g7e.2xlarge networkInfo.networkCards.item.baselineBandwidthInGbps expected '50.0' got '25.0', .peakBandwidthInGbps expected '50.0' got '25.0', .networkPerformance expected '50 Gigabit' got '25 Gigabit', processorInfo.sustainedClockSpeedInGhz expected '2.4' got '3.9'; g7e.24xlarge ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps expected '50000' got '40000', .baselineIops expected '200000' got '160000', .baselineThroughputInMBps expected '6250.0' got '5000.0', maximum* likewise; further mismatches on memoryInfo.sizeInMiB, instanceStorageInfo disks/totalSizeInGB, networkInfo.maximumNetworkInterfaces, networkCards defaultEnaQueueCountPerInterface and the full vCpuInfo.validCores list for g7e.4xlarge/8xlarge/12xlarge/24xlarge/48xlarge.

## Steps to Reproduce
1. Clone this repo and boot the emulator built from it; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay ec2-create-networking-fca-policy-invalid-cidr-range-refused through step task#6 - create a flex-cost-allocation policy, let the fixture delete/refuse it, then call DescribeNetworkingFlexCostAllocationPolicies with that fcap- id and check for HTTP 400 + Response.Errors.Error.Code 'InvalidFlexCostAllocationPolicyID.NotFound'.
3. Causes 2 and 3: in the same fixture step task#4 (pcx document) and in ec2-fca-policy-cidr-range-length-bounds step task#3 (nat document), create a policy whose CidrRangeSpecifications.Prefixes carry a compressed IPv6 CIDR and compare the CidrRange read back with the one submitted.
4. Cause 4: replay ec2-flex-cost-allocation-policy-versions-follow-document-changes to step task#5 - rename the policy, toggle show-back and change the document's reporting granularity, then describe it and compare description / instanceFcaPolicyDocument.ReportingGranularity / latestVersion / showBackEnabled.
5. Cause 5: replay ec2-networking-flex-cost-allocation-cidr-label-pattern step task#4 and inspect the precision of policyCreatedAt, updatedAt and versionExpectedEffectiveAt.
6. Cause 6: replay ec2-catalog-describe-instance-types-c9gd-m5zn step task#14 and diff every g7e.* InstanceTypeInfo (networkInfo, ebsInfo.ebsOptimizedInfo, instanceStorageInfo, memoryInfo, processorInfo, vCpuInfo.validCores) against the recorded response.
