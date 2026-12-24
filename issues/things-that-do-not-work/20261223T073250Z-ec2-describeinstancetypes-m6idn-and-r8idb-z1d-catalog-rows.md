Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-r8idb-z1d ec2-catalog-describe-instance-types-m6a-p5
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m6idn.metal"].networkInfo.networkCards.item[*].networkPerformance
Issue-Related: 20261203T223512Z-ec2-describeinstancetypes-omits-gpuinfo-and-derives-accelerator-family.md
Issue-Related: 20261203T235133Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead.md
Issue-Related: 20261211T223901Z-ec2-static-aws-catalogs-are-synthesized-rather-than.md
Issue-Related: 20261212T203927Z-ec2-describeinstancetypes-m8idb-m8idn-r6i-and-r9g-z1d.md
Issue-Related: 20261220T210241Z-ec2-describeinstancetypes-catalog-rows-carry-derived-hardware-facts.md
Issue-Related: 20261221T111651Z-ec2-describeinstancetypes-catalog-rows-diverge-from-published-instance.md
Issue-Related: 20261221T130216Z-ec2-describeinstancetypes-ebs-attachment-and-ebs-optimized-figures.md
Issue-Related: 20261221T130216Z-ec2-describeinstancetypes-network-card-attributes-diverge-from-aws.md
Issue-Related: 20261222T081152Z-ec2-describeinstancetypes-catalog-rows-diverge-from-recorded-aws.md
Issue-Related: 20261222T135711Z-ec2-describeinstancetypes-serves-synthesized-hardware-facts-instead-of.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 105e7e79d0f8ad9edb876ce942240b732ad60ce6

# ec2 DescribeInstanceTypes m6idn and r8idb-z1d catalog rows serve derived hardware

> _Note: this issue was identified against the code base at commit `105e7e79d0f8ad9edb876ce942240b732ad60ce6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
FOUR net-new causes, all in the instance-type catalog DescribeInstanceTypes reads. Each is a separate catalog page whose row members must be corrected; a fixer must close all four before submitting. None of these four replay keys is carried by any open issue (replay reports owned_by: [] for every one of them), so the many open DescribeInstanceTypes catalog issues — e.g. 20261222T180817Z-ec2-describeinstancetypes-m8in-x8g-x8i-and-z1d-rows.md and 20261220T083051Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead-e99e4c.md — do NOT cover them.

Cause 1 of 4: per-network-card networkPerformance for the m6idn family (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#6).
AWS: recorded behavior only. Smithy: DescribeInstanceTypes -> InstanceTypeInfo.networkInfo.networkCards.item is NetworkCardInfo, whose networkPerformance is an unconstrained String; the per-type figures are catalog data the model carries no values for. The recorded response reports networkCards.item[0].networkPerformance and item[1].networkPerformance as 'Up to 170 Gigabit' for BOTH m6idn.metal and m6idn.32xlarge — i.e. AWS reports the per-card figure, which is lower than and worded differently from the type's aggregate figure.
Emulator: reports '200 Gigabit' on every network card of both types — the aggregate, un-prefixed value, repeated per card.
Why: a client that sizes a single ENA/network card from networkCards[*].networkPerformance (placement of interfaces across cards, EFA/ENA bandwidth planning) reads each card as carrying the whole instance's bandwidth and as a guaranteed rather than a burstable ('Up to ') figure, so it under-provisions cards.
Fix: the instance-type catalog rows read by DescribeInstanceTypes (instance_type_record / instance_type_info, documented at services/service-com-amazonaws-ec2-amazonec2/src/state.rs:41-48) must carry AWS's published per-card networkPerformance string for the m6idn rows instead of deriving it from the type's aggregate performance; the serializer is fine.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#6.

Cause 2 of 4: the r8idb page at fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#14.
AWS: recorded behavior only (same modeled position as Cause 1; InstanceTypeInfo members ebsInfo.ebsOptimizedInfo, ebsInfo.maximumEbsAttachments, instanceStorageInfo.disks, networkInfo.*, vCpuInfo.validCores and the capability flags are all catalog data the Smithy model constrains only by type). The recorded row reports dedicatedHostsSupported false, ebsOptimizedInfo baseline/maximum bandwidth 80000 Mbps, baseline/maximum IOPS 260000, baseline/maximum throughput 10000.0 MBps, maximumEbsAttachments 28, instanceStorageInfo disks count 4 of 1900 GB (total 7600 GB), networkInfo.efaInfo.maximumEfaInterfaces 16, encryptionInTransitSupported true, maximumNetworkInterfaces 80, plus per-card baselineBandwidthInGbps/peakBandwidthInGbps/defaultEnaQueueCountPerInterface/maximumNetworkInterfaces/networkPerformance for cards 0..15, neuronInfo, nitroEnclavesSupport, nitroTpmSupport, rebootMigrationSupport, processorInfo.sustainedClockSpeedInGhz, supportedBootModes, supportedUsageClasses and a validCores list of 64 entries.
Emulator: answers 200 with a row synthesized from the type NAME: dedicatedHostsSupported true, ebsOptimizedInfo 27200 Mbps / 120000 IOPS / 3400.0 MBps, maximumEbsAttachments 18, instanceStorageInfo 9 disks of 1777 GB (total 15993 GB), maximumEfaInterfaces 1, encryptionInTransitSupported false, maximumNetworkInterfaces 15, and correspondingly wrong per-card and validCores values.
Why: every client that plans storage, EBS attachment counts, EFA placement or vCPU core counts off this row gets figures for hardware that does not exist, and emulator-side validation that reads the same catalog (ENA queue maxima, interface-per-card limits) then accepts or refuses launches AWS would not.
Fix: same component — the catalog table must hold AWS's published row for this type rather than deriving it from family/size (services/service-com-amazonaws-ec2-amazonec2/src/state.rs:41-48).
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#14.

Cause 3 of 4: the next r8idb page, step task#15 of the same fixture.
AWS: recorded behavior only. The recorded row reports ebsInfo.ebsOptimizedSupport 'default' with an ebsOptimizedInfo block present (80000 Mbps, 260000 IOPS, 10000.0 MBps), ebsInfo.nvmeSupport 'required', maximumEbsAttachments 64, hypervisor 'nitro', instanceStorageInfo encryptionSupport and nvmeSupport 'required' with 4 disks of 1900 GB (total 7600 GB), memoryInfo.sizeInMiB 2097152, networkInfo.efaInfo.maximumEfaInterfaces 16, enaSrdSupported true, dedicatedHostsSupported false, plus maximumNetworkCards/networkCards/trafficMirroringSupport/nitroTpmInfo/supportedBootModes and validCores.
Emulator: answers 200 with ebsOptimizedSupport 'unsupported' and NO ebsOptimizedInfo block at all, nvmeSupport 'unsupported', maximumEbsAttachments 27, hypervisor 'xen', instanceStorage encryptionSupport/nvmeSupport 'unsupported' with 13 disks of 1846 GB (total 23998 GB), memoryInfo.sizeInMiB 786432, maximumEfaInterfaces 1, dedicatedHostsSupported true.
Why: beyond wrong numbers, the omitted ebsOptimizedInfo and the 'xen'/'unsupported' flags make a current Nitro type look like a previous-generation one, so clients gate Nitro-only features (NVMe, enclaves, EFA, EBS-optimized throughput) off entirely.
Fix: same component as Cause 2; the row must also EMIT ebsOptimizedInfo whenever ebsOptimizedSupport is 'default'.
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#15.

Cause 4 of 4: the z1d page, step task#16 of the same fixture.
AWS: recorded behavior only. The recorded row reports ebsOptimizedInfo 19000 Mbps / 80000 IOPS / 2375.0 MBps, networkInfo.ipv4AddressesPerInterface 30, ipv6AddressesPerInterface 30, maximumNetworkInterfaces 8, networkCards.item baselineBandwidthInGbps 50.0, defaultEnaQueueCountPerInterface 32, maximumNetworkInterfaces 8, networkPerformance '50 Gigabit', plus nitroEnclavesSupport, nitroTpmSupport, processorInfo.sustainedClockSpeedInGhz, supportedBootModes, supportedUsageClasses and a validCores list of 112 entries.
Emulator: answers 200 with 47600 Mbps / 210000 IOPS / 5950.0 MBps, 50 IPv4 and 50 IPv6 addresses per interface, maximumNetworkInterfaces 15, per-card baselineBandwidthInGbps 25.0 and defaultEnaQueueCountPerInterface 8.
Why: the per-interface IP and ENA-queue figures are exactly what RunInstances/AttachNetworkInterface validate against, so a client that provisions secondary IPs or ENA queues up to the reported maxima is accepted here and refused by AWS.
Fix: same component as Cause 2.
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#16.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 82.1%), four clusters, all verdict=mismatch, all status 200 vs 200 (the divergence is the body), all stub_path empty and owned_by empty.

Cause 1 — ec2-catalog-describe-instance-types-m6a-p5#task#6:
  $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m6idn.metal"].networkInfo.networkCards.item[0].networkPerformance: expected 'Up to 170 Gigabit', got '200 Gigabit'
  ...item["m6idn.metal"]...networkCards.item[1].networkPerformance: expected 'Up to 170 Gigabit', got '200 Gigabit'
  ...item["m6idn.32xlarge"]...networkCards.item[0]/[1].networkPerformance: expected 'Up to 170 Gigabit', got '200 Gigabit'

Cause 2 — ec2-catalog-describe-instance-types-r8idb-z1d#task#14 (selection):
  dedicatedHostsSupported: expected 'false', got 'true'
  ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '80000', got '27200'
  ebsInfo.ebsOptimizedInfo.baselineIops: expected '260000', got '120000'
  ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps: expected '10000.0', got '3400.0'
  ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps/maximumIops/maximumThroughputInMBps: expected '80000'/'260000'/'10000.0', got '27200'/'120000'/'3400.0'
  ebsInfo.maximumEbsAttachments: expected '28', got '18'
  instanceStorageInfo.disks.item.count: expected '4', got '9'
  instanceStorageInfo.disks.item.sizeInGB: expected '1900', got '1777'
  instanceStorageInfo.totalSizeInGB: expected '7600', got '15993'
  networkInfo.efaInfo.maximumEfaInterfaces: expected '16', got '1'
  networkInfo.encryptionInTransitSupported: expected 'true', got 'false'
  networkInfo.maximumNetworkInterfaces: expected '80', got '15'
  plus networkCards.item[0..15].{baselineBandwidthInGbps,defaultEnaQueueCountPerInterface,maximumNetworkInterfaces,networkPerformance,peakBandwidthInGbps}, neuronInfo, nitroEnclavesSupport, nitroTpmSupport, rebootMigrationSupport, processorInfo.sustainedClockSpeedInGhz, supportedBootModes.item, supportedUsageClasses.item[0..2] and vCpuInfo.validCores.item[0..63]

Cause 3 — ec2-catalog-describe-instance-types-r8idb-z1d#task#15 (selection):
  ebsInfo.ebsOptimizedInfo: expected {baselineBandwidthInMbps 80000, baselineIops 260000, baselineThroughputInMBps 10000.0, maximumBandwidthInMbps 80000, maximumIops 260000, maximumThroughputInMBps 10000.0}, got None (member absent)
  ebsInfo.ebsOptimizedSupport: expected 'default', got 'unsupported'
  ebsInfo.nvmeSupport: expected 'required', got 'unsupported'
  ebsInfo.maximumEbsAttachments: expected '64', got '27'
  hypervisor: expected 'nitro', got 'xen'
  instanceStorageInfo.disks.item.count/sizeInGB/totalSizeInGB: expected '4'/'1900'/'7600', got '13'/'1846'/'23998'
  instanceStorageInfo.encryptionSupport/nvmeSupport: expected 'required', got 'unsupported'
  memoryInfo.sizeInMiB: expected '2097152', got '786432'
  networkInfo.efaInfo.maximumEfaInterfaces: expected '16', got '1'
  networkInfo.enaSrdSupported: expected 'true', got otherwise; plus enaSupport, encryptionInTransitSupported, ipv4AddressesPerSecondaryInterface, maximumNetworkCards, maximumNetworkInterfaces, networkCards.item, networkPerformance, trafficMirroringSupport, neuronInfo, nitroEnclavesSupport, nitroTpmInfo, nitroTpmSupport, processorInfo.sustainedClockSpeedInGhz, supportedBootModes.item and vCpuInfo.validCores.item[0..95]

Cause 4 — ec2-catalog-describe-instance-types-r8idb-z1d#task#16 (selection):
  ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '19000', got '47600'
  ebsInfo.ebsOptimizedInfo.baselineIops: expected '80000', got '210000'
  ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps: expected '2375.0', got '5950.0'
  ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps/maximumIops/maximumThroughputInMBps: expected '19000'/'80000'/'2375.0', got '47600'/'210000'/'5950.0'
  networkInfo.ipv4AddressesPerInterface: expected '30', got '50'
  networkInfo.ipv6AddressesPerInterface: expected '30', got '50'
  networkInfo.maximumNetworkInterfaces: expected '8', got '15'
  networkInfo.networkCards.item.baselineBandwidthInGbps: expected '50.0', got '25.0'
  networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '32', got '8'
  networkInfo.networkCards.item.maximumNetworkInterfaces: expected '8', got '15'
  networkInfo.networkCards.item.networkPerformance: expected '50 Gigabit', got otherwise; plus peakBandwidthInGbps, networkInfo.networkPerformance, nitroEnclavesSupport, nitroTpmSupport, processorInfo.sustainedClockSpeedInGhz, supportedBootModes.item, supportedUsageClasses.item and vCpuInfo.validCores.item[0..111]

The recorded numbers above are examples of the general defect: the row is computed from the instance type's name/size instead of being looked up, so every member of these pages that AWS publishes per type can diverge, not only the ones a single recording happened to assert.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture ec2-catalog-describe-instance-types-m6a-p5 up to step task#6 — a DescribeInstanceTypes page covering the m6idn family — and compare instanceTypeSet.item[*].networkInfo.networkCards.item[*].networkPerformance against the recorded response.
3. Causes 2-4: replay fixture ec2-catalog-describe-instance-types-r8idb-z1d and compare the DescribeInstanceTypes bodies at steps task#14, task#15 and task#16 against the recorded responses, member by member.
4. Each step answers HTTP 200 with a well-formed body; the divergence is in the catalog values, including the entirely absent ebsInfo.ebsOptimizedInfo block at task#15.
