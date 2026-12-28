Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c1-c9g
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c1-c9g ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.medium"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.metal-24xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8a.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t2.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t2.nano"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t2.nano"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t2.nano"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t2.nano"].processorInfo.sustainedClockSpeedInGhz
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t2.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t4g.2xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t4g.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t8i.medium"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t8i.micro"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t8i.micro"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t8i.nano"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Related: 20261218T014115Z-ec2-describeinstancetypes-instance-type-catalog-data-diverges-from.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# EC2 DescribeInstanceTypes hardware attributes diverge for c8a t2 t4g and t8i rows

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes serves catalog rows whose hardware attributes are derived from a formula (size-index scaling, fixed per-family defaults) instead of the per-type values AWS publishes. Four net-new divergence clusters are bundled here; a fixer must close all four.

Shared shape of the fault — AWS: DescribeInstanceTypes returns per-instance-type hardware facts: networkInfo.networkCards[].baselineBandwidthInGbps / peakBandwidthInGbps / networkPerformance / defaultEnaQueueCountPerInterface / maximumEnaQueueCount, vCpuInfo.validCores, ebsInfo.ebsOptimizedInfo.baselineIops, ebsInfo.maximumEbsAttachments / attachmentLimitType and processorInfo.sustainedClockSpeedInGhz. The model only shapes these members (InstanceTypeInfo); their values per type are recorded behavior only, and the fixtures record them. Emulator: it computes them, so validCores becomes 1..n, baselineBandwidthInGbps becomes a size-scaled number, ENA queue counts collapse to a per-family constant, and burstable rows get generic performance strings. Why: capacity, EBS-attachment and ENA-queue planning built on DescribeInstanceTypes gets wrong limits — notably ENA queue counts, which gate RunInstances network-interface requests, and validCores, which gates CPU-options requests. Fix: the ec2 instance-type catalog data behind DescribeInstanceTypes (per-type rows, not derived values).

Cause 1 of 4 (fixture ec2-catalog-describe-instance-types-c1-c9g, step task#22): c8a rows — c8a.48xlarge vCpuInfo.validCores is served as 1,2,3,... instead of the published core counts (4,6,8,...,24,48); c8a.medium/large/xlarge/2xlarge/4xlarge networkCards.baselineBandwidthInGbps are size-derived; c8a.medium maximumEnaQueueCount, c8a.metal-24xl ebsInfo.maximumEbsAttachments and c8a.metal-48xl ebsInfo.attachmentLimitType also diverge.
Cause 2 of 4 (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#7): t2 rows — t2.nano networkPerformance (both on the row and on its network card) is 'Very Low' instead of 'Low to Moderate', its peakBandwidthInGbps and sustainedClockSpeedInGhz are wrong, and t2.xlarge/2xlarge baselineBandwidthInGbps are served as the peak value.
Cause 3 of 4 (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#10): t4g rows — defaultEnaQueueCountPerInterface is a constant 2 for t4g.xlarge and t4g.2xlarge instead of the per-size values (4 and 8).
Cause 4 of 4 (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#11): t8i rows — t8i.nano/micro maximumEnaQueueCount is 2 instead of 1, and t8i.micro/medium ebsInfo.ebsOptimizedInfo.baselineIops are above the published values.

The open issues "ec2 DescribeInstanceTypes m6idn and r8idb-z1d catalog rows serve derived hardware" (20261223T073250Z) and "ec2 DescribeInstanceTypes catalog rows for the t9g trn1 and r8idb-z1d families carry defaulted hardware attributes" (20261224T201502Z) describe the same family of defect for other rows but carry none of these four replay keys.

## Evidence
Status 200 vs 200 in all four clusters; divergences are value_mismatch under $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="..."].
c1-c9g#task#22: validCores.item[0..11] expected '4','6','8','10','12','14','16','18','20','22','24','48', got '1','2','3',...,'12'; c8a.large networkCards.baselineBandwidthInGbps expected '0.937', got '0.26'.
r8idb-z1d#task#7: t2.nano networkPerformance expected 'Low to Moderate', got 'Very Low'; t2.nano peakBandwidthInGbps expected '0.512', got '1.024'; t2.nano sustainedClockSpeedInGhz expected '2.4', got '2.5'; t2.xlarge baselineBandwidthInGbps expected '0.75', got '1.024'; t2.2xlarge expected '1.0', got '1.024'.
r8idb-z1d#task#10: t4g.xlarge defaultEnaQueueCountPerInterface expected '4', got '2'; t4g.2xlarge expected '8', got '2'.
r8idb-z1d#task#11: t8i.nano/t8i.micro maximumEnaQueueCount expected '1', got '2'; t8i.micro baselineIops expected '500', got '750'; t8i.medium expected '2000', got '3000'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay ec2-catalog-describe-instance-types-c1-c9g step task#22 and ec2-catalog-describe-instance-types-r8idb-z1d steps task#7, task#10 and task#11 — each is a DescribeInstanceTypes call for a page of families.
3. Compare the named members of each instanceTypeSet row against the recording.
