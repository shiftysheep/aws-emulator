Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c1-c9g
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c1-c9g ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.12xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.16xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.4xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.8xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.large"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.medium"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.metal"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c6g.xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.12xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.16xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.4xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.8xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.large"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.medium"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.metal"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9gd.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkCards.item[*].peakBandwidthInGbps
Issue-Related: 20261121T084716Z-ec2-describeinstancetypes-t2-t3a-t4g-t8i-x2idn-and.md
Issue-Related: 20261202T035921Z-ec2-describeinstancetypes-catalog-rows-diverge-per-instance-family-absent.md
Issue-Related: 20261214T092347Z-ec2-describeinstancetypes-validcores-enumeration-and-per-card-ena.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# ec2 DescribeInstanceTypes instance-type catalog data diverges from AWS across families

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
5 causes. DescribeInstanceTypes answers 200 with the right envelope and the right set of instance types, but the per-type attribute table behind it diverges from AWS: some columns are computed by a rule that is not AWS's, and some members are not emitted at all. 70 mismatch clusters across the ec2-catalog-describe-instance-types-* fixtures share this one table; the five causes below are its distinct column families, each with a fixture/step a fixer can re-replay. Smithy: InstanceTypeInfo members currentGeneration, vCpuInfo.validCores, ebsInfo.ebsOptimizedInfo (baselineBandwidthInMbps/baselineThroughputInMBps/maximumBandwidthInMbps/maximumThroughputInMBps), ebsInfo.attachmentLimitType, networkInfo.networkCards (maximumEnaQueueCount, maximumEnaQueueCountPerInterface, defaultEnaQueueCountPerInterface, additionalFlexibleNetworkInterfaces, baselineBandwidthInGbps, peakBandwidthInGbps), networkInfo.ipv4AddressesPerInterface / ipv6AddressesPerInterface / maximumNetworkInterfaces, gpuInfo; the values themselves are recorded behavior only (the model fixes the shapes, not the catalog).

Cause 1 of 5: currentGeneration is reported true for every instance type.
  AWS: currentGeneration is false for the previous-generation families and true only for the current ones - the recording shows false for the whole c6g, c6gd, c6i, c7g and c7gd families (all sizes including .metal).
  Emulator: 'true' for every type in those families.
  Why: a client that filters on current-generation to choose a type, or that warns on previous-generation usage, gets the opposite answer for whole families.
  Fix: the instance-type catalog data (the currentGeneration column), not the serializer.
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#10 (same divergence on #task#11, #task#13, #task#17, #task#18).

Cause 2 of 5: ebsOptimizedInfo throughput is rounded instead of derived from the bandwidth.
  AWS: baselineThroughputInMBps and maximumThroughputInMBps are the exact bandwidth-to-throughput conversion of the matching Mbps value (so they carry full binary precision, e.g. 156.25039999999998 for c7g.xlarge), and baselineBandwidthInMbps / maximumBandwidthInMbps carry the per-type values.
  Emulator: emits a rounded figure (156.25) and, for several types, bandwidth values that do not match the recorded ones.
  Why: a client comparing throughput numbers against AWS's published or previously observed values sees a different number for the same type.
  Fix: the catalog's EBS-optimized column (store/derive the values as AWS reports them rather than rounding).
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#17.

Cause 3 of 5: networkCards ENA-queue members are missing or wrong.
  AWS: every network card reports maximumEnaQueueCount, maximumEnaQueueCountPerInterface, additionalFlexibleNetworkInterfaces and defaultEnaQueueCountPerInterface for the type (e.g. a 12xlarge card with default 16 per interface, max 64 per interface, 192 total).
  Emulator: maximumEnaQueueCount, maximumEnaQueueCountPerInterface and additionalFlexibleNetworkInterfaces are absent from the card entirely, and defaultEnaQueueCountPerInterface is a constant (8) rather than the per-type value.
  Why: this is the same table RunInstances/CreateFleet validate ENA queue counts against, so a client cannot discover the limits it will be held to, and the fields its tooling reads are simply not there.
  Fix: the catalog's networkCards column plus the DescribeInstanceTypes serializer for those members.
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#22.

Cause 4 of 5: vCpuInfo.validCores enumerates consecutive integers instead of AWS's valid core counts.
  AWS: validCores lists the core counts the type actually supports (for a 32-vCPU type: 1, 2, 4, 8, 12, 16, 20, 24 ... up to the full core count).
  Emulator: lists consecutive integers from 1 (..., 5, 6, 7, 8, 9 ...), so entries past the first few are wrong and the list length differs.
  Why: a client that offers CpuOptions.CoreCount choices from validCores will offer counts RunInstances rejects.
  Fix: the catalog's vCpuInfo column (valid core enumeration per type).
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#22 (same cluster as cause 3; also present on ec2-catalog-describe-instance-types-c9gd-m5zn#task#13).

Cause 5 of 5: per-type network, storage, EBS-attachment and GPU attributes carry default values rather than the type's own.
  AWS: each type reports its own networkInfo.ipv4AddressesPerInterface / ipv6AddressesPerInterface / maximumNetworkInterfaces / networkPerformance / peakBandwidthInGbps / baselineBandwidthInGbps, ebsInfo.attachmentLimitType ('dedicated' on the newer metal types), instanceStorageInfo disk sizes, and gpuInfo (gpus.count, gpus.logicalGpuCount, totalGpuMemoryInMiB) - e.g. the recording shows g7.12xlarge with 2 GPUs, 65536 MiB total GPU memory, 64 IPv4/IPv6 addresses per interface and 12 network interfaces.
  Emulator: serves family-wide defaults instead (g7.12xlarge as 4 GPUs / 131072 MiB, 30 addresses per interface, 8 interfaces; attachmentLimitType 'shared' where AWS says 'dedicated'; baselineBandwidthInGbps 0.52 where AWS says 0.55), and dedicatedHostsSupported false where AWS says true.
  Why: capacity planning, GPU scheduling and ENI-budget decisions made from these fields are wrong for the affected types, and the values contradict what RunInstances then enforces.
  Fix: the instance-type catalog data for these columns.
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#1 and ec2-catalog-describe-instance-types-c9gd-m5zn#task#13.

## Evidence
Replay of simparity-wire-aws-v1 (service ec2): 70 DescribeInstanceTypes mismatch clusters, all in the ec2-catalog-describe-instance-types-* fixtures, all status 200 vs 200 - body only. Representative, ec2-catalog-describe-instance-types-c1-c9g#task#10: instanceTypeSet.item[instanceType="c6g.*"].currentGeneration expected 'false', got 'true' for all nine c6g sizes (and likewise for c6gd, c6i, c7g, c7gd in task#11/#13/#17/#18). #task#17: item[c7g.xlarge].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps expected '156.25039999999998', got '156.25'. #task#22: item[c8a.12xlarge].networkInfo.networkCards.item.maximumEnaQueueCount missing (expected '192'), .maximumEnaQueueCountPerInterface missing (expected '64'), .additionalFlexibleNetworkInterfaces missing (expected '0'), .defaultEnaQueueCountPerInterface expected '16' got '8'; item[c8a.8xlarge].vCpuInfo.validCores.item[4..8] expected '8','12','16','20','24', got '5','6','7','8','9'. ec2-catalog-describe-instance-types-c9gd-m5zn#task#1: item[c9gd.medium].networkInfo.networkCards.item.baselineBandwidthInGbps expected '0.55' got '0.52'; item[c9gd.metal-48xl].ebsInfo.attachmentLimitType expected 'dedicated' got 'shared'. #task#13: item[g7.12xlarge].gpuInfo.gpus.item.count expected '2' got '4', .totalGpuMemoryInMiB expected '65536' got '131072', .networkInfo.ipv4AddressesPerInterface expected '64' got '30', .maximumNetworkInterfaces expected '12' got '8', .dedicatedHostsSupported expected 'true' got 'false'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1. 2. Call DescribeInstanceTypes with InstanceType filters for the c6g/c6gd/c6i/c7g/c7gd families and read currentGeneration (cause 1). 3. Read c7g.xlarge ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps (cause 2). 4. Read c8a.12xlarge networkInfo.networkCards.item ENA-queue members and c8a.8xlarge vCpuInfo.validCores (causes 3 and 4). 5. Read c9gd.medium networkCards.baselineBandwidthInGbps, c9gd.metal-48xl ebsInfo.attachmentLimitType and the g7 family gpuInfo/networkInfo (cause 5). 6. Compare each against the recorded response of the named fixture step.
