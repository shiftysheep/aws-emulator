Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-m6a-p5 ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].gpuInfo.gpus.item.count
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].gpuInfo.gpus.item.logicalGpuCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].gpuInfo.totalGpuMemoryInMiB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.12xlarge"].vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].networkInfo.efaInfo.maximumEfaInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.24xlarge"].vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.2xlarge"].vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.2xlarge"].vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.2xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.2xlarge"].vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].networkInfo.efaInfo.maximumEfaInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.48xlarge"].vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.4xlarge"].vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.4xlarge"].vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.4xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.4xlarge"].vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.8xlarge"].vCpuInfo.defaultCores
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.8xlarge"].vCpuInfo.defaultThreadsPerCore
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.8xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7e.8xlarge"].vCpuInfo.validThreadsPerCore.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8id.24xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8id.24xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9g.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9g.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Related: 20261219T040114Z-ec2-describeinstancetypes-c8id-g7e-and-r7i-rows-omit.md
Issue-Related: 20261220T210241Z-ec2-describeinstancetypes-catalog-rows-carry-derived-hardware-facts.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2 g7e m8id r9g instance-type rows carry wrong memory, EBS attachmentLimitType and network-card facts

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
Three net-new DescribeInstanceTypes catalog causes, each a page of the instance-type table whose rows the emulator derives from the type's size suffix instead of serving AWS's published per-type hardware facts. All three clusters are reported with an empty owned_by, i.e. no open issue carries their replay keys.

Cause 1 of 3 — the g7e family's rows are size-scaled rather than published.
AWS: recorded behavior only (DescribeInstanceTypes returns a read-only catalog; the Smithy model fixes the shape, not the values). For g7e.2xlarge AWS reports memoryInfo.sizeInMiB 65536, instanceStorageInfo disks sizeInGB/totalSizeInGB 1900, ebsInfo.ebsOptimizedInfo baseline 2000 Mbps / 8000 IOPS / 250.0 MBps and maximum 5000 Mbps / 20000 IOPS / 625.0 MBps, networkInfo.ipv4AddressesPerInterface 64 and flexibleEnaQueuesSupport 'unsupported'. The same page diverges on g7e.4xlarge/8xlarge/12xlarge/24xlarge/48xlarge across vCpuInfo (defaultCores, defaultThreadsPerCore, validCores, validThreadsPerCore), gpuInfo, processorInfo.sustainedClockSpeedInGhz, networkInfo.networkCards and networkPerformance.
Emulator: serves values that are a fixed function of the size suffix — for g7e.2xlarge memory 32768 MiB, local disk 500 GB, EBS baseline/maximum exactly doubled (4000/16000/500.0 and 8000/32000/1000.0), ipv4AddressesPerInterface 15 and flexibleEnaQueuesSupport 'supported'.
Why: capacity planners, instance selectors and anything that sizes an EBS or ENA budget off DescribeInstanceTypes compute from numbers AWS never publishes, and a launch validated against them can be refused (or wrongly admitted) by paths that use the real limits.
Fix: the ec2 instance-type catalog table (the static per-type data the DescribeInstanceTypes handler reads), not the serializer — the g7e rows must be published facts per type, not size-derived.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#14.

Cause 2 of 3 — m8id bare-metal attachmentLimitType and 24xlarge interface count.
AWS: ebsInfo.attachmentLimitType is 'dedicated' for m8id.metal-48xl and m8id.metal-96xl, and networkInfo.maximumNetworkInterfaces (and networkCards.item.maximumNetworkInterfaces) is 16 for m8id.24xlarge.
Emulator: 'shared' for both metal sizes and 20 interfaces for m8id.24xlarge.
Why: attachmentLimitType is what a client uses to decide whether EBS attachments compete with the instance's other devices; 'shared' on a dedicated-limit type gives the wrong attachment budget, and an over-stated interface maximum lets a client plan an ENI layout AWS refuses.
Fix: same instance-type catalog table — the m8id rows.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#22.

Cause 3 of 3 — r9g attachmentLimitType and baseline network bandwidth.
AWS: r9g.metal-48xl ebsInfo.attachmentLimitType is 'dedicated'; r9g.medium networkInfo.networkCards.item.baselineBandwidthInGbps is 0.55.
Emulator: 'shared', and 0.52 Gbps.
Why: as cause 2; the bandwidth figure is also an interpolated value rather than the published one, so per-type network baselines cannot be trusted on any family.
Fix: same instance-type catalog table — the r9g rows.
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#4.

Scope note for the fixer: this replay reports 27 unowned DescribeInstanceTypes catalog clusters in total across the ec2-catalog-describe-instance-types-* fixtures; the three named above are the ones bundled here, and they share one root cause (size-derived rows), so a table-level fix should be re-replayed against the whole ec2-catalog-describe-instance-types-* family.

Related but NOT covering: 20261221T111651Z-ec2-describeinstancetypes-catalog-rows-diverge-from-published-instance.md, 20261220T210241Z-ec2-describeinstancetypes-catalog-rows-carry-derived-hardware-facts.md and 20261218T152314Z-ec2-describeinstancetypes-seven-catalog-pages-still-serve-wrong.md describe the same family on other pages; none carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1, all three steps HTTP 200/200 with body divergences:

1) ec2-catalog-describe-instance-types-c9gd-m5zn#task#14 — e.g. item[instanceType="g7e.2xlarge"]: memoryInfo.sizeInMiB expected '65536' got '32768'; instanceStorageInfo.totalSizeInGB expected '1900' got '500'; ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps expected '2000' got '4000'; baselineIops expected '8000' got '16000'; baselineThroughputInMBps expected '250.0' got '500.0'; maximumBandwidthInMbps expected '5000' got '8000'; maximumIops expected '20000' got '32000'; maximumThroughputInMBps expected '625.0' got '1000.0'; networkInfo.ipv4AddressesPerInterface expected '64' got '15'; networkInfo.flexibleEnaQueuesSupport expected 'unsupported' got 'supported' (the cluster's key list extends the same divergence across g7e.4xlarge, 8xlarge, 12xlarge, 24xlarge and 48xlarge vCpuInfo/gpuInfo/networkCards/processorInfo members)

2) ec2-catalog-describe-instance-types-m6a-p5#task#22 — item[m8id.metal-48xl].ebsInfo.attachmentLimitType expected 'dedicated' got 'shared'; item[m8id.metal-96xl] likewise; item[m8id.24xlarge].networkInfo.maximumNetworkInterfaces expected '16' got '20'; item[m8id.24xlarge].networkInfo.networkCards.item.maximumNetworkInterfaces expected '16' got '20'

3) ec2-catalog-describe-instance-types-r8idb-z1d#task#4 — item[r9g.metal-48xl].ebsInfo.attachmentLimitType expected 'dedicated' got 'shared'; item[r9g.medium].networkInfo.networkCards.item.baselineBandwidthInGbps expected '0.55' got '0.52'

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#14: DescribeInstanceTypes over the g7e family and compare memoryInfo, instanceStorageInfo, ebsInfo.ebsOptimizedInfo and networkInfo members against the recorded page.
3. Fixture ec2-catalog-describe-instance-types-m6a-p5, step task#22: compare ebsInfo.attachmentLimitType for m8id.metal-48xl/metal-96xl and the m8id.24xlarge interface maximums.
4. Fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#4: compare r9g.metal-48xl attachmentLimitType and r9g.medium baselineBandwidthInGbps.
