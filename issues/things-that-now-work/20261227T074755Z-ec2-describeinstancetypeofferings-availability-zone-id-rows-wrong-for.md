Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-type-offerings-az-id-c4
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-type-offerings-az-id-c4 ec2-catalog-describe-instance-type-offerings-az-id-c5ad ec2-catalog-describe-instance-type-offerings-az-id-c6in ec2-catalog-describe-instance-type-offerings-az-id-i9g ec2-catalog-describe-instance-type-offerings-az-id-i9ge ec2-catalog-describe-instance-type-offerings-az-id-m8gb ec2-catalog-describe-instance-type-offerings-az-id-m8gn ec2-catalog-describe-instance-type-offerings-az-id-r6idn ec2-catalog-describe-instance-type-offerings-az-id-r6in ec2-catalog-describe-instance-type-offerings-az-id-r8gb ec2-catalog-describe-instance-type-offerings-az-id-r8gn ec2-catalog-describe-instance-type-offerings-az-id-c8gn ec2-catalog-describe-instance-type-offerings-az-id-f2 ec2-catalog-describe-instance-type-offerings-az-id-g4dn ec2-catalog-describe-instance-type-offerings-az-id-m5zn ec2-catalog-describe-instance-type-offerings-az-id-t2 ec2-catalog-describe-instance-type-offerings-az-id-z1d ec2-catalog-describe-instance-type-offerings-az-id-g5 ec2-catalog-describe-instance-type-offerings-az-id-x2iedn ec2-catalog-describe-instance-type-offerings-az-id-g5g ec2-catalog-describe-instance-type-offerings-az-id-im4gn ec2-catalog-describe-instance-type-offerings-az-id-is4gen ec2-catalog-describe-instance-type-offerings-az-id-m4 ec2-catalog-describe-instance-type-offerings-az-id-r4 ec2-catalog-describe-instance-type-offerings-az-id-x1e ec2-catalog-describe-instance-type-offerings-az-id-x2iezn ec2-catalog-describe-instance-type-offerings-az-id-g7 ec2-catalog-describe-instance-type-offerings-az-id-h1
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypeOfferings|2xx->2xx|$.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[*]
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# EC2 DescribeInstanceTypeOfferings availability-zone-id rows wrong for c4 through h1 families

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypeOfferings

## Description
DescribeInstanceTypeOfferings with LocationType=availability-zone-id serves an offering table that is a cross-product of instance type x every zone in the Region, instead of the per-(type, zone) offering set AWS publishes. Ten net-new divergence clusters, all on the same operation and the same step (task#1 of each catalog fixture), are bundled here; a fixer must close all ten before submitting.

Shared shape of the fault — AWS: DescribeInstanceTypeOfferings returns one InstanceTypeOffering{instanceType, locationType, location} per location that actually offers the type; LocationType=availability-zone-id makes `location` the AZ id (Smithy: LocationType enum [region, availability-zone, availability-zone-id, outpost]; InstanceTypeOffering members instanceType/locationType/location). Which AZ ids offer a given type, and the size list per family, is recorded behavior only — the fixtures record it per family. Emulator: it emits every size of the family in every AZ id it knows (usw2-az1..usw2-az4), sorted zone-major/type-major, so rows appear for zones AWS does not offer the type in, whole metal sizes are absent, and per-type zone assignment is wrong. Why: capacity-planning and launch-targeting clients read this operation to pick a subnet/AZ; they will place instances in a zone that does not offer the type, and will not see metal sizes that do exist. Fix: the ec2 instance-type offering catalog data plus the DescribeInstanceTypeOfferings handler that projects it per LocationType.

Cause 1 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-c4, step task#1): c4 sizes (large/xlarge/2xlarge/4xlarge/8xlarge) are additionally offered in usw2-az4 (items 15-19 extra) where the recording offers none.
Cause 2 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-c5ad, step task#1): the c5ad rows are emitted zone-major for usw2-az3 where the recording's set pairs specific sizes with az1/az2/az4 only.
Cause 3 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-c6in, step task#1): all ten c6in sizes are extra in usw2-az4 (items 30-39); the same cluster covers i9g, i9ge, m8gb, m8gn, r6idn, r6in, r8gb and r8gn.
Cause 4 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-c8gn, step task#1): the c8gn.metal-24xl and c8gn.metal-48xl offerings are missing from every zone, and the remaining rows shift up into their positions.
Cause 5 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-f2, step task#1): f2.48xlarge/f2.6xlarge are bound to the wrong AZ ids and f2 rows are extra in usw2-az4.
Cause 6 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-g4dn, step task#1): all seven g4dn sizes are extra in usw2-az4; the cluster also covers m5zn, t2 and z1d.
Cause 7 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-g5, step task#1): all eight g5 sizes are extra in usw2-az4; the cluster also covers x2iedn.
Cause 8 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-g5g, step task#1): all six g5g sizes are extra in usw2-az4; the cluster also covers im4gn, is4gen, m4, r4, x1e and x2iezn.
Cause 9 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-g7, step task#1): g7.metal is offered in all four AZ ids where the recording offers g7.12xlarge/8xlarge/48xlarge in those positions and g7.metal in none.
Cause 10 of 10 (fixture ec2-catalog-describe-instance-type-offerings-az-id-h1, step task#1): h1 sizes are bound to usw2-az2 instead of the recorded az1/az3 pairs and are additionally extra in usw2-az4.

The open issue "EC2 instance type catalog rows and offerings diverge from AWS" (20261224T112456Z-ec2-instance-type-catalog-rows-and-offerings-diverge.md) covers related catalog work but carries none of these replay keys, so none of these ten clusters is exercised by it.

## Evidence
Status 200 vs 200 in every cluster; the divergence is in $.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[*].
Representative (ec2-catalog-describe-instance-type-offerings-az-id-c4#task#1): items[15..19] are extra — emulator returns {'instanceType': 'c4.2xlarge', 'locationType': 'availability-zone-id', 'location': 'usw2-az4'} (and c4.4xlarge/8xlarge/large/xlarge likewise) where the recording has no item at those positions.
ec2-catalog-describe-instance-type-offerings-az-id-c8gn#task#1: item[3] expected {'instanceType': 'c8gn.metal-48xl', 'location': 'usw2-az2'}, got {'instanceType': 'c8gn.2xlarge', 'location': 'usw2-az1'}; item[40] expected {'instanceType': 'c8gn.metal-24xl', 'location': 'usw2-az1'}, got None.
ec2-catalog-describe-instance-type-offerings-az-id-g7#task#1: item[6] expected {'instanceType': 'g7.12xlarge', 'location': 'usw2-az4'}, got {'instanceType': 'g7.metal', 'location': 'usw2-az1'}; item[27] expected None, got {'instanceType': 'g7.metal', 'location': 'usw2-az4'}.
ec2-catalog-describe-instance-type-offerings-az-id-h1#task#1: item[4] expected {'instanceType': 'h1.16xlarge', 'location': 'usw2-az3'}, got the same type at 'usw2-az2'; items[12..15] extra in 'usw2-az4'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. For each listed fixture, step task#1 issues DescribeInstanceTypeOfferings with LocationType=availability-zone-id and a Filter on instance-type for that family.
3. Compare $.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[*] against the recording: the emulator's set contains (type, zone) pairs the recording does not, omits metal sizes, and orders rows zone-major.
