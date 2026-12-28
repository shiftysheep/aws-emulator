Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-type-offerings-az-id-i4i
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-type-offerings-az-id-i4i ec2-catalog-describe-instance-type-offerings-az-id-i7i ec2-catalog-describe-instance-type-offerings-az-id-i7ie ec2-catalog-describe-instance-type-offerings-az-id-i8g ec2-catalog-describe-instance-type-offerings-az-id-i8ge ec2-catalog-describe-instance-type-offerings-az-id-inf1 ec2-catalog-describe-instance-type-offerings-az-id-inf2 ec2-catalog-describe-instance-type-offerings-az-id-m2 ec2-catalog-describe-instance-type-offerings-az-id-m5 ec2-catalog-describe-instance-type-offerings-az-id-r6g
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypeOfferings|2xx->2xx|$.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[*]
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 DescribeInstanceTypeOfferings maps instance types onto the wrong availability-zone ids

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypeOfferings

## Description
10 causes, one fault, one per instance family: DescribeInstanceTypeOfferings with LocationType='availability-zone-id' answers 200 with an instanceTypeOfferingSet whose (instanceType, location) pairs do not match the Region's published offerings. Two things are wrong at once and both are visible in every cause: (a) the zone coverage -- for current-generation families the emulator never offers the type in usw2-az4 although the recording does, while for the retired m2 family it offers usw2-az4 although the recording does not; (b) the enumeration order -- the emulator emits the set grouped by zone (all of usw2-az1, then az2, then az3) with types sorted lexically inside each group, so the item at a given index names a different offering than the recording at that index even where both contain the pair.

Smithy (services/service-com-amazonaws-ec2-amazonec2): DescribeInstanceTypeOfferings takes LocationType -> LocationType and returns InstanceTypeOfferings -> InstanceTypeOfferingsList (xmlName instanceTypeOfferingSet), paginated with pageSize MaxResults (@range min 5 max 1000). The model says nothing about which zone offers which instance type, so which pairs exist is recorded behavior only -- the requirement here is the recorded offering set per family, not any particular zone name of one run.

Cause 1 of 10 -- i4i: the recording offers i4i.12xlarge, i4i.metal, i4i.2xlarge, i4i.8xlarge, i4i.xlarge, i4i.4xlarge and i4i.32xlarge in usw2-az4; the emulator returns az1/az2/az3 rows at those indices and no az4 row for the family. Traces: ec2-catalog-describe-instance-type-offerings-az-id-i4i#task#1.
Cause 2 of 10 -- i7i: same shape; i7i.4xlarge, i7i.metal-48xl, i7i.48xlarge, i7i.xlarge, i7i.large, i7i.2xlarge, i7i.8xlarge expected in usw2-az4. Traces: ec2-catalog-describe-instance-type-offerings-az-id-i7i#task#1.
Cause 3 of 10 -- i7ie. Traces: ec2-catalog-describe-instance-type-offerings-az-id-i7ie#task#1.
Cause 4 of 10 -- i8g. Traces: ec2-catalog-describe-instance-type-offerings-az-id-i8g#task#1.
Cause 5 of 10 -- i8ge. Traces: ec2-catalog-describe-instance-type-offerings-az-id-i8ge#task#1.
Cause 6 of 10 -- inf1: four pairs diverge, the emulator repeating inf1.xlarge across zones where the recording has distinct types in usw2-az4. Traces: ec2-catalog-describe-instance-type-offerings-az-id-inf1#task#1.
Cause 7 of 10 -- inf2. Traces: ec2-catalog-describe-instance-type-offerings-az-id-inf2#task#1.
Cause 8 of 10 -- m2: the opposite direction. The emulator returns three EXTRA rows (m2.2xlarge, m2.4xlarge, m2.xlarge in usw2-az4) that the recording does not contain at all -- so the fault is not simply 'az4 is missing', it is that the offering map is synthesized rather than carried. Traces: ec2-catalog-describe-instance-type-offerings-az-id-m2#task#1.
Cause 9 of 10 -- m5. Traces: ec2-catalog-describe-instance-type-offerings-az-id-m5#task#1.
Cause 10 of 10 -- r6g. Traces: ec2-catalog-describe-instance-type-offerings-az-id-r6g#task#1.

Why: this is the API a client calls to decide where it can launch. A placement planner that filters candidate subnets by zone id will exclude a zone that does offer the type (every current-generation family above) and include one that does not (m2), so launches are attempted in the wrong zone or valid capacity is never considered. The index-order divergence additionally breaks any client that pages the set or compares it positionally.

Fix: the ec2 crate's instance-type catalog state -- the per-(instanceType, zone) offering map backing DescribeInstanceTypeOfferings must be carried as data for LocationType='availability-zone-id' rather than derived, and the response must be emitted in the recorded enumeration order instead of grouped-by-zone-then-sorted.

Note: a per-run zone NAME is not the requirement here; what diverges is which types are offered in which zone id and in what order, which is identical in every replay.

## Evidence
Representative (ec2-catalog-describe-instance-type-offerings-az-id-i4i#task#1), status 200 both sides: $.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[3] expected {'instanceType': 'i4i.12xlarge', 'location': 'usw2-az4', 'locationType': 'availability-zone-id'}, got {'instanceType': 'i4i.2xlarge', 'location': 'usw2-az1', ...}; item[7], item[8], item[10], item[17], item[21] diverge the same way and item[32] expected {'instanceType': 'i4i.32xlarge', 'location': 'usw2-az4', ...} but got None. For m2 the direction reverses: item[9], item[10], item[11] are 'extra (expected None, got {'instanceType': 'm2.2xlarge'|'m2.4xlarge'|'m2.xlarge', 'location': 'usw2-az4'})'. Each of the ten fixtures is its own single-step cluster.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-catalog-describe-instance-type-offerings-az-id-i4i, step task#1: DescribeInstanceTypeOfferings with LocationType='availability-zone-id' and a filter on the i4i family.
3. Compare $.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[*] with the recording: no usw2-az4 rows are returned and the surviving rows are in a different order.
4. Repeat for each fixture#step in trace_ids; ec2-catalog-describe-instance-type-offerings-az-id-m2#task#1 shows the extra-row direction.
