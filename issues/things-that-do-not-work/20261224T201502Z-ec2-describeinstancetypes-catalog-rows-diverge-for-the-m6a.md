Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-p5e-r8id
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-p5e-r8id ec2-catalog-describe-instance-types-m6a-p5
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*].maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*].peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.gpuInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.instanceStorageInfo.disks.item.count
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.instanceStorageInfo.disks.item.sizeInGB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.instanceStorageInfo.totalSizeInGB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.efaInfo.maximumEfaInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.phcSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6id.2xlarge"].hibernationSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6id.4xlarge"].hibernationSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6id.large"].hibernationSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6id.xlarge"].hibernationSupported
Issue-Related: 20261203T235133Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead.md
Issue-Related: 20261212T203927Z-ec2-describeinstancetypes-m8idb-m8idn-r6i-and-r9g-z1d.md
Issue-Related: 20261220T210241Z-ec2-describeinstancetypes-catalog-rows-carry-derived-hardware-facts.md
Issue-Related: 20261221T111651Z-ec2-describeinstancetypes-catalog-rows-diverge-from-published-instance.md
Issue-Related: 20261221T130216Z-ec2-describeinstancetypes-ebs-attachment-and-ebs-optimized-figures.md
Issue-Related: 20261221T130216Z-ec2-describeinstancetypes-network-card-attributes-diverge-from-aws.md
Issue-Related: 20261222T081152Z-ec2-describeinstancetypes-catalog-rows-diverge-from-recorded-aws.md
Issue-Related: 20261222T135711Z-ec2-describeinstancetypes-serves-synthesized-hardware-facts-instead-of.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ec2 DescribeInstanceTypes catalog rows diverge for the m6a-p5 and p5e-r8id families

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
This bundle carries 7 net-new causes, all on DescribeInstanceTypes reference data: the emulator answers 200 with a well-formed InstanceTypeInfo document whose VALUES for the instance types in these fixtures are not the ones AWS publishes. No open issue owns any of these replay keys (the only neighbouring open issue, 'ec2 DescribeInstanceTypeOfferings maps instance types onto the wrong availability-zone ids', is about offerings-to-AZ mapping, not instance-type attributes, and does not cover them). A fixer must close all 7 causes below before submitting.

Shared shape of the fault — AWS: Smithy ec2#DescribeInstanceTypes returns InstanceTypes (xmlName instanceTypeSet) of ec2#InstanceTypeInfo; the model documents what each member MEANS (ec2#VCpuInfo.ValidCores 'The valid number of cores that can be configured for the instance type', ec2#EbsOptimizedInfo.BaselineBandwidthInMbps/BaselineIops/BaselineThroughputInMBps and the Maximum* triple, NetworkInfo.NetworkPerformance, ProcessorInfo.SustainedClockSpeedInGhz, GpuInfo, InstanceStorageInfo, HibernationSupported, NitroEnclavesSupport) but not the per-type values, so for the concrete numbers this is recorded behavior only: the recording is the statement of what AWS returns for each type. The general requirement is that the catalog row served for an instance type is that type's real published hardware description, internally consistent (validCores must be the real core-count ladder for the type's default core count; a GPU type must carry gpuInfo; EBS baseline/maximum figures must be the type's real figures), not a value synthesized from the type name or a generic default. Emulator: the catalog table backing the operation carries synthesized/defaulted rows, so the shape is right and the content is wrong. Why: DescribeInstanceTypes is the sizing oracle — clients pick instance types from validCores/vCpuInfo, decide whether a type can be hibernated, whether it exposes GPUs, how many ENIs or EBS volumes they may attach, and what EBS bandwidth they may provision. Every one of those decisions is taken from these fields, so a wrong row silently produces a wrong launch plan (a capacity planner that reads maximumEbsAttachments 14 instead of 64, or sees no gpuInfo on an accelerated type, plans something AWS rejects or mis-provisions). Fix: the static instance-type catalog/state table that backs the DescribeInstanceTypes handler in the ec2 service crate (services/service-com-amazonaws-ec2-amazonec2) — the serializer is fine, the rows are wrong; several causes show a systematic generator bug (a core ladder produced by adding a fixed offset, a networkPerformance string rendered as an aggregate instead of AWS's '<cards>x <per-card> Gigabit' form) rather than individual typos.

Cause 1 of 7: validCores ladder is offset and networkPerformance is rendered as an aggregate (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#39, 200/200). AWS: the type's core ladder starts at its smallest valid core count and networkInfo.networkPerformance is the recorded '4x 100 Gigabit' (AWS words multi-card performance as '<card count>x <per-card speed> Gigabit'). Emulator: every validCores entry is shifted up by two (expected 2,4,6,8,...; got 4,6,8,10,...) and networkPerformance is collapsed to '400 Gigabit'. Why: a client enumerating valid core counts cannot request the type's smallest core configuration, and a client parsing networkPerformance for card layout loses the card count.

Cause 2 of 7: validCores ladder has the wrong step and an extra element (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#1, 200/200). AWS: the recorded ladder is 12,24,36,48,60,72,84,96 — multiples of the type's per-socket core count, eight entries. Emulator: 8,12,16,20,24,28,32,64,96 — nine entries, a different step, and a trailing extra entry (item[8] extra). Why: a client validating a CpuOptions core count against this list accepts counts AWS refuses and rejects counts AWS accepts.

Cause 3 of 7: interface limits are the generic default instead of the type's (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#2, 200/200). AWS: networkInfo.maximumNetworkInterfaces is the type's real ENI limit (recorded 64) and each networkCards entry reports its own maximumNetworkInterfaces (recorded 4). Emulator: maximumNetworkInterfaces 15 and every networkCards[i].maximumNetworkInterfaces 1; sustainedClockSpeedInGhz and validCores also diverge. Why: ENI-per-instance planning (multi-card, multi-ENI launches) is computed from exactly these two numbers, so a client under-provisions interfaces or a launch validator refuses a legal RunInstances.

Cause 4 of 7: processor clock and core ladder diverge (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#3, 200/200). AWS: processorInfo.sustainedClockSpeedInGhz is the type's real sustained clock (recorded 2.4) and the ladder starts at 4. Emulator: 3.5, and the ladder starts at 2 (expected 4,6,8,...; got 2,4,6,...). Why: benchmark/cost tooling that normalises by clock speed mis-ranks the type.

Cause 5 of 7: per-card peak bandwidth and Nitro Enclaves support diverge (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#4, 200/200). AWS: networkCards[0].peakBandwidthInGbps is the card's real peak (recorded 350.0) and nitroEnclavesSupport is 'supported' for this type. Emulator: 400.0 and 'unsupported' (plus the clock-speed and validCores divergences of cause 4). Why: a client that gates enclave-based workloads on nitroEnclavesSupport concludes the type cannot run them and picks another type.

Cause 6 of 7: an accelerated type is served with no gpuInfo and with generic storage/EBS figures (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#5, 200/200). AWS: an accelerated type carries gpuInfo (recorded: 8 GPUs, totalGpuMemoryInMiB 2037504), dedicatedHostsSupported false, ebsInfo.attachmentLimitType 'dedicated', maximumEbsAttachments 64, the EBS baseline==maximum triple at the type's real figures (recorded 80000 Mbps / 400000 IOPS / 10000.0 MB/s) and instanceStorageInfo describing the type's real disks (recorded 4 disks of 7600 GB, total 30400 GB). Emulator: gpuInfo is absent entirely; dedicatedHostsSupported true; attachmentLimitType 'shared'; maximumEbsAttachments 14; the EBS triple 40800/180000/5100.0; instanceStorageInfo 13 disks of 1846 GB totalling 23998 GB; memoryInfo, efaInfo, networkCards, phcSupport, rebootMigrationSupport, vCpuInfo.defaultCores/defaultThreadsPerCore also diverge. Why: the missing gpuInfo is the worst of these — a GPU-selection flow that filters on gpuInfo finds no accelerators on an accelerated type and either fails or silently selects CPU-only capacity.

Cause 7 of 7: hibernationSupported is inverted for a whole size family (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#19, 200/200). AWS: hibernationSupported is 'false' for r6id.large, r6id.xlarge, r6id.2xlarge and r6id.4xlarge. Emulator: 'true' for all four. Why: a client that reads hibernationSupported before launching with HibernationOptions.Configured=true is told the type supports hibernation, launches, and the launch is refused — the catalog promised a capability the type does not have.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout; all steps answered HTTP 200 with the expected status, so every delta below is response CONTENT.

Cause 1 — ec2-catalog-describe-instance-types-m6a-p5#task#39 (cluster also covers task#40), DescribeInstanceTypes, 200/200:
  $.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkPerformance: value_mismatch (expected '4x 100 Gigabit', got '400 Gigabit')
  $...vCpuInfo.validCores.item[0..14]: value_mismatch (expected '2','4','6','8','10','12','14','16','18','20','22','24','26','28','30'; got '4','6','8','10','12','14','16','18','20','22','24','26','28','30','32')

Cause 2 — ec2-catalog-describe-instance-types-p5e-r8id#task#1, 200/200:
  $...vCpuInfo.validCores.item[0..7]: value_mismatch (expected '12','24','36','48','60','72','84','96'; got '8','12','16','20','24','28','32','64')
  $...vCpuInfo.validCores.item[8]: extra (expected None, got '96')

Cause 3 — ec2-catalog-describe-instance-types-p5e-r8id#task#2, 200/200:
  $...networkInfo.maximumNetworkInterfaces: value_mismatch (expected '64', got '15')
  $...networkInfo.networkCards.item[0..15].maximumNetworkInterfaces: value_mismatch (expected '4', got '1') — every card
  plus $...processorInfo.sustainedClockSpeedInGhz and $...vCpuInfo.validCores.item[0..95]

Cause 4 — ec2-catalog-describe-instance-types-p5e-r8id#task#3, 200/200:
  $...processorInfo.sustainedClockSpeedInGhz: value_mismatch (expected '2.4', got '3.5')
  $...vCpuInfo.validCores.item[0..14]: value_mismatch (expected '4','6','8','10','12','14','16','18','20','22','24','26','28','30','32'; got '2','4','6','8','10','12','14','16','18','20','22','24','26','28','30')

Cause 5 — ec2-catalog-describe-instance-types-p5e-r8id#task#4, 200/200:
  $...networkInfo.networkCards.item[0].peakBandwidthInGbps: value_mismatch (expected '350.0', got '400.0')
  $...nitroEnclavesSupport: value_mismatch (expected 'supported', got 'unsupported')
  $...processorInfo.sustainedClockSpeedInGhz: value_mismatch (expected '2.4', got '3.5')
  plus the validCores ladder

Cause 6 — ec2-catalog-describe-instance-types-p5e-r8id#task#5, 200/200:
  $...gpuInfo: missing (expected {'gpus': {'item': {'count': '8', 'gpuPartitionSize': '1.0', 'logicalGpuCount': '8', 'manufacturer': 'NVIDIA', 'memoryInfo': {'sizeInMiB': '254688'}, 'name': 'Rubin', 'workloadSet': {'item': 'ml-ai'}}}, 'totalGpuMemoryInMiB': '2037504'}, got None)
  $...dedicatedHostsSupported: value_mismatch (expected 'false', got 'true')
  $...ebsInfo.attachmentLimitType: value_mismatch (expected 'dedicated', got 'shared')
  $...ebsInfo.maximumEbsAttachments: value_mismatch (expected '64', got '14')
  $...ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps / maximumBandwidthInMbps: value_mismatch (expected '80000', got '40800')
  $...ebsInfo.ebsOptimizedInfo.baselineIops / maximumIops: value_mismatch (expected '400000', got '180000')
  $...ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps / maximumThroughputInMBps: value_mismatch (expected '10000.0', got '5100.0')
  $...instanceStorageInfo.disks.item.count: value_mismatch (expected '4', got '13'); .sizeInGB (expected '7600', got '1846'); .totalSizeInGB (expected '30400', got '23998')
  plus memoryInfo.sizeInMiB, networkInfo.efaInfo.maximumEfaInterfaces, networkInfo.maximumNetworkCards/maximumNetworkInterfaces/networkCards.item/networkPerformance/secondaryNetworkSupported/trafficMirroringSupport/connectionTrackingConfiguration.defaultTcpEstablishedTimeout/ipv4AddressesPerSecondaryInterface, phcSupport, rebootMigrationSupport, vCpuInfo.defaultCores, vCpuInfo.defaultThreadsPerCore, vCpuInfo.validCores.item[0..95], vCpuInfo.validThreadsPerCore.item

Cause 7 — ec2-catalog-describe-instance-types-p5e-r8id#task#19, 200/200:
  $...instanceTypeSet.item[instanceType="r6id.large"].hibernationSupported: value_mismatch (expected 'false', got 'true')
  same for r6id.xlarge, r6id.2xlarge, r6id.4xlarge

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it, then replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture ec2-catalog-describe-instance-types-m6a-p5 and compare step task#39's DescribeInstanceTypes body — networkInfo.networkPerformance must be the recorded '<cards>x <per-card> Gigabit' string and vCpuInfo.validCores must start at the type's smallest valid core count.
3. Causes 2-7: replay fixture ec2-catalog-describe-instance-types-p5e-r8id and compare steps task#1, task#2, task#3, task#4, task#5 and task#19 field by field against the recorded instanceTypeSet entries (validCores ladder, maximumNetworkInterfaces and per-card maximumNetworkInterfaces, sustainedClockSpeedInGhz, peakBandwidthInGbps, nitroEnclavesSupport, gpuInfo presence, ebsInfo/ebsOptimizedInfo figures, instanceStorageInfo, hibernationSupported).
4. Every one of those steps is expected 200 and actual 200: assert on the body, not the status.
5. Re-replay both fixtures in full after the fix — the same fixtures carry further DescribeInstanceTypes steps that diverge from the same catalog table.
