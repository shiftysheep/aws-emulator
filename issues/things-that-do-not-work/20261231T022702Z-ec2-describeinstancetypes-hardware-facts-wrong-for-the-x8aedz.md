Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Step: task#31
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="x8aedz.12xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="x8aedz.metal-12xl"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="x8g.metal-24xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="x8g.metal-48xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Related: 20261222T135711Z-ec2-describeinstancetypes-serves-synthesized-hardware-facts-instead-of.md
Issue-Related: 20261222T180817Z-ec2-describeinstancetypes-m8in-x8g-x8i-and-z1d-rows.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# EC2 DescribeInstanceTypes hardware facts wrong for the x8aedz and x8g families

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 with instanceTypeSet rows whose hardware facts are not the published facts for the requested instance-type families. Two families diverge; both are served from the same catalog, so both causes live in the same table but each family's row set has to be corrected and re-replayed separately.

Cause 1 of 2: the x8aedz family rows (ec2-catalog-describe-instance-types-r8idb-z1d#task#31).
AWS: DescribeInstanceTypes publishes a fixed, per-instance-type hardware description. Smithy: DescribeInstanceTypes -> DescribeInstanceTypesResult.InstanceTypes (xmlName instanceTypeSet) of InstanceTypeInfo, carrying EbsInfo (EbsOptimizedInfo baseline/maximum BandwidthInMbps, Iops, ThroughputInMBps; MaximumEbsAttachments; AttachmentLimitType), InstanceStorageInfo (Disks.Count/SizeInGB, TotalSizeInGB), MemoryInfo.SizeInMiB, VCpuInfo (DefaultCores, DefaultThreadsPerCore, ValidCores, ValidThreadsPerCore), NetworkInfo (NetworkCards, NetworkPerformance, BandwidthWeightings, Ipv4/Ipv6 addresses per interface, EnaSrdSupported, TrafficMirroringSupport, SecondaryNetworkSupported), ProcessorInfo.SustainedClockSpeedInGhz and RebootMigrationSupport. The model constrains the shape, not the per-type values, so the required values are recorded behavior only: the recording is the published catalog row for each x8aedz size.
Emulator: every x8aedz size diverges on the same groups of members. For the bare-metal sizes the EBS facts are those of a smaller, non-dedicated size - attachmentLimitType is answered 'shared' where the recording has 'dedicated', maximumEbsAttachments is 24 where the recording has 79, and the EbsOptimizedInfo quadruple is scaled down (baseline/maximum BandwidthInMbps 20400 vs 60000, Iops 90000 vs 240000, ThroughputInMBps 2550.0 vs 7500.0). Instance-store geometry is wrong in both directions (disks.item.count 3 vs 2, disks.item.sizeInGB 1900 vs 3800, totalSizeInGB 5700 vs 7600). The virtual sizes additionally diverge on memoryInfo.sizeInMiB, vCpuInfo.defaultCores/defaultThreadsPerCore and the whole validCores list, processorInfo.sustainedClockSpeedInGhz, rebootMigrationSupport, hibernationSupported, nitroEnclavesSupport and the NetworkInfo block (bandwidthWeightings, connectionTrackingConfiguration.defaultTcpEstablishedTimeout, enaSrdSupported, ipv4/ipv6 addresses per interface, maximumNetworkInterfaces, the networkCards entries and networkPerformance, secondaryNetworkSupported, trafficMirroringSupport).
Why: a client sizing storage, EBS throughput or ENI/queue budgets from DescribeInstanceTypes (capacity planners, Auto Scaling/Fleet instance selection, cost tooling) picks or rejects the wrong size, and the figures it reports back to its own users are wrong. The 'shared' vs 'dedicated' attachmentLimitType and the attachment count also change whether a client believes a volume can be attached at all.
Fix: the instance-type catalog data that DescribeInstanceTypes serves - the x8aedz rows of the ec2 service crate's instance-type table, not the serializer; the rows must be carried verbatim rather than derived from a smaller size of the family.
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#31.

Cause 2 of 2: the x8g family rows (ec2-catalog-describe-instance-types-r8idb-z1d#task#32).
AWS: same operation and same members as cause 1; required values are recorded behavior only.
Emulator: every x8g size diverges. x8g.metal-48xl answers autoRecoverySupported 'false' where the recording has 'true', ebsInfo.attachmentLimitType 'shared' where the recording has 'dedicated', maximumEbsAttachments 27 where the recording has 79, and EbsOptimizedInfo figures that are close but not the published ones (baseline/maximum BandwidthInMbps 40800 vs 40000, Iops 180000 vs 240000, ThroughputInMBps 5100.0 vs 5000.0). networkInfo.bandwidthWeightings is omitted entirely where the recording carries item ['default','ebs-1','vpc-1'], and networkInfo.efaInfo/efaSupported are omitted where the recording carries maximumEfaInterfaces. The same omissions and wrong values repeat across x8g.2xlarge/12xlarge/16xlarge/24xlarge/48xlarge, which additionally diverge on flexibleEnaQueuesSupport, ipv4AddressesPerSecondaryInterface, enaSrdSupported, the networkCards entries (baselineBandwidthInGbps, peakBandwidthInGbps, networkPerformance, defaultEnaQueueCountPerInterface, interfaceTypeSet), networkPerformance, secondaryNetworkSupported, trafficMirroringSupport, processorInfo.sustainedClockSpeedInGhz and the validCores list.
Why: as cause 1 - and the missing bandwidthWeightings and efaInfo/efaSupported make an EFA-capable, ENA-bandwidth-weighted size look incapable, so a client that filters on those members (HPC placement, network-weighting configuration) will never select it.
Fix: the same instance-type catalog table, x8g rows; the EFA and bandwidth-weighting members must be emitted for the sizes that support them instead of being dropped.
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#32.

Related open issues cover other families and do NOT cover these rows: 20261230T143459Z-ec2-describeinstancetypes-hardware-facts-wrong-for-i9g-i9ge.md (i9g/i9ge/r8gd), 20261227T074755Z-ec2-describeinstancetypes-hardware-attributes-diverge-for-c8a-t2.md (c8a/t2/t4g/t8i) and 20261229T063001Z-ec2-2-net-new-ena-queue-causes-describeinstancetypes.md (m8idn.12xlarge ENA queues).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, both steps verdict=mismatch, status 200 expected and 200 actual (the divergence is in the body).

ec2-catalog-describe-instance-types-r8idb-z1d#task#31 (DescribeInstanceTypes, x8aedz), excerpt:
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.attachmentLimitType: expected 'dedicated', got 'shared'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.maximumEbsAttachments: expected '79', got '24'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '60000', got '20400'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.ebsOptimizedInfo.baselineIops: expected '240000', got '90000'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps: expected '7500.0', got '2550.0'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps: expected '60000', got '20400'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.ebsOptimizedInfo.maximumIops: expected '240000', got '90000'
  $...item[instanceType="x8aedz.metal-24xl"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps: expected '7500.0', got '2550.0'
  $...item[instanceType="x8aedz.metal-24xl"].instanceStorageInfo.disks.item.count: expected '2', got '3'
  $...item[instanceType="x8aedz.metal-24xl"].instanceStorageInfo.disks.item.sizeInGB: expected '3800', got '1900'
  $...item[instanceType="x8aedz.metal-24xl"].instanceStorageInfo.totalSizeInGB: expected '7600', got '5700'
  ... the same members plus memoryInfo.sizeInMiB, vCpuInfo.*, networkInfo.* and rebootMigrationSupport diverge for x8aedz.large, .3xlarge, .6xlarge, .12xlarge, .24xlarge, .metal-12xl

ec2-catalog-describe-instance-types-r8idb-z1d#task#32 (DescribeInstanceTypes, x8g), excerpt:
  $...item[instanceType="x8g.metal-48xl"].autoRecoverySupported: expected 'true', got 'false'
  $...item[instanceType="x8g.metal-48xl"].ebsInfo.attachmentLimitType: expected 'dedicated', got 'shared'
  $...item[instanceType="x8g.metal-48xl"].ebsInfo.maximumEbsAttachments: expected '79', got '27'
  $...item[instanceType="x8g.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '40000', got '40800'
  $...item[instanceType="x8g.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineIops: expected '240000', got '180000'
  $...item[instanceType="x8g.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps: expected '5000.0', got '5100.0'
  $...item[instanceType="x8g.metal-48xl"].networkInfo.bandwidthWeightings: missing (expected {'item': ['default','ebs-1','vpc-1']}, got None)
  $...item[instanceType="x8g.metal-48xl"].networkInfo.efaInfo: missing (expected {'maximumEfaInterfaces': '1'}, got None)
  $...item[instanceType="x8g.metal-48xl"].networkInfo.efaSupported: diverges
  ... the same groups diverge for x8g.2xlarge, .12xlarge, .16xlarge, .24xlarge, .48xlarge

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#31: call ec2 DescribeInstanceTypes for the x8aedz family and compare the instanceTypeSet rows with the recorded response - ebsInfo.attachmentLimitType, ebsInfo.maximumEbsAttachments, the ebsOptimizedInfo quadruple and instanceStorageInfo disk geometry diverge on every size.
3. Step task#32 of the same fixture: call DescribeInstanceTypes for the x8g family - autoRecoverySupported, the same ebsInfo members, and the absent networkInfo.bandwidthWeightings / efaInfo / efaSupported diverge.
