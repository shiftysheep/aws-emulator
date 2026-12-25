Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].networkInfo.trafficMirroringSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.medium"].processorInfo.sustainedClockSpeedInGhz
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].hibernationSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].networkInfo.trafficMirroringSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.micro"].processorInfo.sustainedClockSpeedInGhz
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].hibernationSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].networkInfo.trafficMirroringSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.nano"].processorInfo.sustainedClockSpeedInGhz
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].hibernationSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].networkInfo.trafficMirroringSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t9g.small"].processorInfo.sustainedClockSpeedInGhz
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="trn1.32xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*].baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*].defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*].networkPerformance
Issue-Related: 20261203T235133Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead.md
Issue-Related: 20261211T223901Z-ec2-static-aws-catalogs-are-synthesized-rather-than.md
Issue-Related: 20261212T203927Z-ec2-describeinstancetypes-m8idb-m8idn-r6i-and-r9g-z1d.md
Issue-Related: 20261220T210241Z-ec2-describeinstancetypes-catalog-rows-carry-derived-hardware-facts.md
Issue-Related: 20261221T111651Z-ec2-describeinstancetypes-catalog-rows-diverge-from-published-instance.md
Issue-Related: 20261221T130216Z-ec2-describeinstancetypes-ebs-attachment-and-ebs-optimized-figures.md
Issue-Related: 20261221T130216Z-ec2-describeinstancetypes-network-card-attributes-diverge-from-aws.md
Issue-Related: 20261222T081152Z-ec2-describeinstancetypes-catalog-rows-diverge-from-recorded-aws.md
Issue-Related: 20261222T135711Z-ec2-describeinstancetypes-serves-synthesized-hardware-facts-instead-of.md
Issue-Related: 20261223T073250Z-ec2-describeinstancetypes-m6idn-and-r8idb-z1d-catalog-rows.md
Issue-Related: 20261224T201502Z-ec2-describeinstancetypes-catalog-rows-diverge-for-the-m6a.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ec2 DescribeInstanceTypes catalog rows for the t9g trn1 and r8idb-z1d families carry defaulted hardware attributes

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
This bundle carries 4 net-new causes on DescribeInstanceTypes, all in fixture ec2-catalog-describe-instance-types-r8idb-z1d. They are the same class of defect as the companion issue filed for the m6a-p5/p5e-r8id fixtures ('ec2 DescribeInstanceTypes catalog rows diverge for the m6a-p5 and p5e-r8id families') but are distinct replay keys that no open issue owns, so they must be closed separately. A fixer must close all 4 causes below before submitting.

Shared shape of the fault — AWS: Smithy ec2#DescribeInstanceTypes returns InstanceTypes (xmlName instanceTypeSet) of ec2#InstanceTypeInfo. The model documents member semantics (ec2#EbsOptimizedInfo's Baseline*/Maximum* triple, ec2#VCpuInfo.ValidCores, NetworkInfo.NetworkPerformance, EbsInfo.EbsOptimizedSupport/NvmeSupport, InstanceStorageInfo.EncryptionSupport/NvmeSupport, Hypervisor, NeuronInfo, NitroTpmInfo, SupportedBootModes, SupportedUsageClasses, CurrentGeneration) but not the per-type values; for the concrete values this is recorded behavior only and the recording states what AWS returns. The requirement is that each catalog row is the type's real published hardware description rather than a generic default: a current-generation Nitro type must report hypervisor 'nitro', nvme/encryption 'required', its real EBS-optimized figures and its real EFA/ENI/boot-mode/usage-class support, and a type AWS marks currentGeneration false must not be advertised as current. Emulator: the rows are populated from generic defaults ('xen' hypervisor, 'unsupported' nvme/encryption/ebsOptimizedSupport, one EFA interface, 15 ENIs, currentGeneration true for everything) and from a synthesized core ladder. Why: DescribeInstanceTypes is the sizing and capability oracle; a client reads it to decide whether a type can take an EFA fabric, whether its instance store is NVMe/encrypted, whether it is EBS-optimized at all, and whether it is still current. Defaulted rows make legal plans look illegal and vice versa. Fix: the static instance-type catalog/state table behind the DescribeInstanceTypes handler in the ec2 service crate (services/service-com-amazonaws-ec2-amazonec2) — the serializer emits the right shapes, the stored rows are wrong, and the pattern (generic defaults plus a generated core ladder) points at the table's default row rather than individual entries.

Cause 1 of 4: the burstable t9g sizes are served with defaulted EBS, network and burst attributes (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#12, 200/200; affects t9g.nano, t9g.micro, t9g.small and t9g.medium identically). AWS: for each of those sizes ebsInfo.attachmentLimitType is 'dedicated', the EBS-optimized figures are the size's real baseline/maximum pair (for t9g.micro: 87 Mbps / 500 IOPS / 10.875 MB/s baseline and 6000 Mbps / 20000 IOPS / 750.0 MB/s maximum), maximumEbsAttachments 32, hibernationSupported 'false', networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout 350, enaSrdSupported 'false', flexibleEnaQueuesSupport 'unsupported'. Emulator: 'shared', 71/375/8.875 and 4750/18750/593.75, 27 attachments, hibernationSupported 'true', defaultTcpEstablishedTimeout 432000, enaSrdSupported 'true', flexibleEnaQueuesSupport 'supported'; the per-card network figures, ipv4AddressesPerSecondaryInterface and sustainedClockSpeedInGhz diverge too. Why: the defaulted connection-tracking timeout (432000 vs 350) and the inverted ENA-SRD/flexible-queue flags tell a client that a burstable size has large-flow networking features it does not have, and the inverted hibernationSupported makes it launch with HibernationOptions on a type AWS refuses.

Cause 2 of 4: a previous-generation accelerated family is advertised as current and its network performance is collapsed (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#13, 200/200). AWS: trn1.2xlarge and trn1.32xlarge report currentGeneration 'false', and trn1.32xlarge's networkInfo.networkPerformance is '8x 100 Gigabit' (AWS words multi-card performance as '<card count>x <per-card speed> Gigabit'). Emulator: currentGeneration 'true' for both, and networkPerformance '800 Gigabit'. Why: currentGeneration is how a client filters a modernisation/renewal plan — every type looking current means no type is ever flagged; and a client parsing networkPerformance for the card layout loses the card count.

Cause 3 of 4: an EFA/multi-card type is served with single-card, single-EFA defaults (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#14, 200/200). AWS: networkInfo.efaInfo.maximumEfaInterfaces is the type's real EFA count (recorded 16), encryptionInTransitSupported 'true', maximumNetworkInterfaces 80, dedicatedHostsSupported 'false', the EBS triple 80000 Mbps / 260000 IOPS / 10000.0 MB/s with maximumEbsAttachments 28, instanceStorageInfo 4 disks of 1900 GB totalling 7600 GB, and every networkCards entry carries its own bandwidth/queue/interface figures. Emulator: maximumEfaInterfaces 1, encryptionInTransitSupported 'false', maximumNetworkInterfaces 15, dedicatedHostsSupported 'true', the EBS triple 27200/120000/3400.0 with 18 attachments, 9 disks of 1777 GB totalling 15993 GB, and uniform defaulted networkCards rows; neuronInfo, nitroEnclavesSupport, nitroTpmSupport, supportedBootModes, supportedUsageClasses and the validCores ladder also diverge. Why: an HPC/ML client sizes its EFA fabric from maximumEfaInterfaces and its collective topology from the per-card figures — reading 1 instead of 16 it cannot place a multi-rail job at all, and encryptionInTransitSupported 'false' makes it refuse the type for data-in-transit-encrypted workloads.

Cause 4 of 4: a Nitro type is served as a Xen, non-NVMe, non-EBS-optimized row with no ebsOptimizedInfo at all (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#15, 200/200). AWS: hypervisor 'nitro'; ebsInfo.ebsOptimizedSupport 'default' with the ebsOptimizedInfo structure present (80000 Mbps / 260000 IOPS / 10000.0 MB/s baseline and maximum) and nvmeSupport 'required'; maximumEbsAttachments 64; instanceStorageInfo encryptionSupport and nvmeSupport 'required' over 4 disks of 1900 GB (7600 GB total); memoryInfo.sizeInMiB 2097152; efaInfo.maximumEfaInterfaces 16. Emulator: hypervisor 'xen'; ebsOptimizedSupport 'unsupported' and ebsOptimizedInfo missing entirely; nvmeSupport 'unsupported'; 27 attachments; instance-store encryption and NVMe 'unsupported' over 13 disks of 1846 GB (23998 GB total); memoryInfo.sizeInMiB 786432; maximumEfaInterfaces 1; enaSrdSupported, enaSupport, encryptionInTransitSupported, maximumNetworkCards/Interfaces, networkCards.item, networkPerformance, trafficMirroringSupport, neuronInfo, nitroEnclavesSupport, nitroTpmInfo/nitroTpmSupport, supportedBootModes, sustainedClockSpeedInGhz and validCores also diverge. Why: hypervisor and nvmeSupport are branch conditions in real client code (ENA/NVMe driver selection, UEFI boot, instance-store encryption assumptions); a 'xen'/'unsupported' row makes a client take the legacy path for a modern type, and the absent ebsOptimizedInfo leaves EBS-bandwidth planning with no data at all while ebsOptimizedSupport claims the type is not EBS-optimized.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout; every step below answered the expected HTTP 200, so all deltas are response CONTENT. All four clusters are in fixture ec2-catalog-describe-instance-types-r8idb-z1d.

Cause 1 — step task#12, DescribeInstanceTypes, 200/200 (shown for t9g.micro; t9g.nano, t9g.small and t9g.medium carry the same divergences):
  $...item[instanceType="t9g.micro"].ebsInfo.attachmentLimitType: value_mismatch (expected 'dedicated', got 'shared')
  $...ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '87', got '71'
  $...ebsInfo.ebsOptimizedInfo.baselineIops: expected '500', got '375'
  $...ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps: expected '10.875', got '8.875'
  $...ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps: expected '6000', got '4750'
  $...ebsInfo.ebsOptimizedInfo.maximumIops: expected '20000', got '18750'
  $...ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps: expected '750.0', got '593.75'
  $...ebsInfo.maximumEbsAttachments: expected '32', got '27'
  $...hibernationSupported: expected 'false', got 'true'
  $...networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout: expected '350', got '432000'
  $...networkInfo.enaSrdSupported: expected 'false', got 'true'
  $...networkInfo.flexibleEnaQueuesSupport: expected 'unsupported', got 'supported'
  plus networkInfo.ipv4AddressesPerSecondaryInterface, networkInfo.networkCards.item.{baselineBandwidthInGbps,defaultEnaQueueCountPerInterface,maximumEnaQueueCount,maximumEnaQueueCountPerInterface,networkPerformance,peakBandwidthInGbps}, networkInfo.networkPerformance, networkInfo.secondaryNetworkSupported, networkInfo.trafficMirroringSupport, processorInfo.sustainedClockSpeedInGhz — for all four t9g sizes

Cause 2 — step task#13, 200/200:
  $...item[instanceType="trn1.2xlarge"].currentGeneration: value_mismatch (expected 'false', got 'true')
  $...item[instanceType="trn1.32xlarge"].currentGeneration: value_mismatch (expected 'false', got 'true')
  $...item[instanceType="trn1.32xlarge"].networkInfo.networkPerformance: value_mismatch (expected '8x 100 Gigabit', got '800 Gigabit')

Cause 3 — step task#14, 200/200:
  $...networkInfo.efaInfo.maximumEfaInterfaces: expected '16', got '1'
  $...networkInfo.encryptionInTransitSupported: expected 'true', got 'false'
  $...networkInfo.maximumNetworkInterfaces: expected '80', got '15'
  $...dedicatedHostsSupported: expected 'false', got 'true'
  $...ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps / maximumBandwidthInMbps: expected '80000', got '27200'
  $...ebsInfo.ebsOptimizedInfo.baselineIops / maximumIops: expected '260000', got '120000'
  $...ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps / maximumThroughputInMBps: expected '10000.0', got '3400.0'
  $...ebsInfo.maximumEbsAttachments: expected '28', got '18'
  $...instanceStorageInfo.disks.item.count: expected '4', got '9'; .sizeInGB: expected '1900', got '1777'; .totalSizeInGB: expected '7600', got '15993'
  plus networkCards.item[0..15].{baselineBandwidthInGbps,defaultEnaQueueCountPerInterface,maximumNetworkInterfaces,networkPerformance,peakBandwidthInGbps}, networkInfo.networkPerformance, neuronInfo, nitroEnclavesSupport, nitroTpmSupport, processorInfo.sustainedClockSpeedInGhz, rebootMigrationSupport, supportedBootModes.item, supportedUsageClasses.item[0..2], vCpuInfo.validCores.item[0..63]

Cause 4 — step task#15, 200/200:
  $...ebsInfo.ebsOptimizedInfo: missing (expected {'baselineBandwidthInMbps': '80000', 'baselineIops': '260000', 'baselineThroughputInMBps': '10000.0', 'maximumBandwidthInMbps': '80000', 'maximumIops': '260000', 'maximumThroughputInMBps': '10000.0'}, got None)
  $...ebsInfo.ebsOptimizedSupport: expected 'default', got 'unsupported'
  $...ebsInfo.nvmeSupport: expected 'required', got 'unsupported'
  $...ebsInfo.maximumEbsAttachments: expected '64', got '27'
  $...hypervisor: expected 'nitro', got 'xen'
  $...instanceStorageInfo.encryptionSupport / nvmeSupport: expected 'required', got 'unsupported'
  $...instanceStorageInfo.disks.item.count: expected '4', got '13'; .sizeInGB: expected '1900', got '1846'; .totalSizeInGB: expected '7600', got '23998'
  $...memoryInfo.sizeInMiB: expected '2097152', got '786432'
  $...networkInfo.efaInfo.maximumEfaInterfaces: expected '16', got '1'
  plus networkInfo.{enaSrdSupported,enaSupport,encryptionInTransitSupported,ipv4AddressesPerSecondaryInterface,maximumNetworkCards,maximumNetworkInterfaces,networkCards.item,networkPerformance,trafficMirroringSupport}, neuronInfo, nitroEnclavesSupport, nitroTpmInfo, nitroTpmSupport, processorInfo.sustainedClockSpeedInGhz, supportedBootModes.item, vCpuInfo.validCores.item[0..95]

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it, then replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Replay fixture ec2-catalog-describe-instance-types-r8idb-z1d and compare the DescribeInstanceTypes bodies of steps task#12, task#13, task#14 and task#15 against the recorded instanceTypeSet entries.
3. Cause 1 (task#12): for each t9g size check attachmentLimitType, the six ebsOptimizedInfo figures, maximumEbsAttachments, hibernationSupported, connectionTrackingConfiguration.defaultTcpEstablishedTimeout, enaSrdSupported and flexibleEnaQueuesSupport.
4. Cause 2 (task#13): check currentGeneration on both trn1 sizes and trn1.32xlarge's networkInfo.networkPerformance string form.
5. Cause 3 (task#14): check efaInfo.maximumEfaInterfaces, encryptionInTransitSupported, maximumNetworkInterfaces, the per-card networkCards figures, the EBS triple and instanceStorageInfo.
6. Cause 4 (task#15): check hypervisor, ebsInfo.ebsOptimizedSupport plus the presence of ebsOptimizedInfo, ebsInfo.nvmeSupport, instanceStorageInfo.encryptionSupport/nvmeSupport and memoryInfo.sizeInMiB.
7. All four steps are expected 200 and actual 200: assert on the body, not the status. Re-replay the fixture in full after the fix — further steps of it read the same catalog table.
