Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-type-offerings-az-id-m5dn
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-type-offerings-az-id-m5dn ec2-catalog-describe-instance-type-offerings-az-id-m5n ec2-catalog-describe-instance-type-offerings-az-id-m8azn ec2-catalog-describe-instance-type-offerings-az-id-r5b ec2-catalog-describe-instance-type-offerings-az-id-r5n ec2-catalog-describe-instance-type-offerings-az-id-x9g ec2-catalog-describe-instance-type-offerings-az-id-x9gd ec2-catalog-describe-instance-type-offerings-az-id-mac-m4max ec2-catalog-describe-instance-type-offerings-az-id-mac2-m1ultra ec2-catalog-describe-instance-type-offerings-az-id-mac2-m2 ec2-catalog-describe-instance-type-offerings-az-id-mac2-m2pro ec2-catalog-describe-instance-type-offerings-az-id-p4de ec2-catalog-describe-instance-type-offerings-az-id-u-3tb1 ec2-catalog-describe-instance-type-offerings-az-id-u7i-12tb ec2-catalog-describe-instance-type-offerings-az-id-u7i-6tb ec2-catalog-describe-instance-type-offerings-az-id-u7i-8tb ec2-catalog-describe-instance-type-offerings-az-id-u7in-16tb ec2-catalog-describe-instance-type-offerings-az-id-p3dn ec2-catalog-describe-instance-type-offerings-az-id-u7in-32tb ec2-catalog-describe-instance-type-offerings-az-id-p5en ec2-catalog-describe-instance-type-offerings-az-id-p6-b200 ec2-catalog-describe-instance-type-offerings-az-id-p6-b300 ec2-catalog-describe-instance-type-offerings-az-id-r5d ec2-catalog-describe-instance-type-offerings-az-id-trn1 ec2-catalog-describe-instance-type-offerings-az-id-u-6tb1 ec2-catalog-describe-instance-type-offerings-az-id-x1 ec2-catalog-describe-instance-type-offerings-az-id-vt1 ec2-catalog-describe-instance-type-offerings-az-id-x2idn ec2-catalog-describe-instance-type-offerings-az-id-x8aedz ec2-catalog-describe-instance-type-offerings-az-id-x8g
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypeOfferings|2xx->2xx|$.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[*]
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: df6de625cdc635798664fd41bfae7616720a3d60

# EC2 DescribeInstanceTypeOfferings serves availability-zone-id offerings AWS does not offer

> _Note: this issue was identified against the code base at commit `df6de625cdc635798664fd41bfae7616720a3d60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypeOfferings

## Description
Two net-new causes, one root fault: the emulator's instance-type-offering catalog does not model per-instance-type availability-zone membership when LocationType is 'availability-zone-id'. It answers HTTP 200 on every one of these steps, so the divergence is entirely in the served offering rows. A fixer must close BOTH causes before submitting; between them they cover 15 divergence clusters (31 affected steps) of DescribeInstanceTypeOfferings, all listed under Traces and in Issue-Trace-Ids.

Cause 1 of 2: offerings are emitted for availability-zone ids in which AWS offers that instance type at all.
AWS: Smithy: DescribeInstanceTypeOfferings.LocationType -> enum LocationType values region | availability-zone | availability-zone-id | outpost; output InstanceTypeOfferings (xmlName instanceTypeOfferingSet) -> InstanceTypeOffering{instanceType, locationType, location}, where Location's doc states 'The identifier for the location. This depends on the location type.' The model does not enumerate which zone offers which type, so the per-type zone membership is recorded behavior only: AWS returns one row per (instanceType, zone) pair that the zone actually offers, and NO row for a zone that does not offer it — a filtered family is therefore offered in a strict subset of the Region's zone ids, not in all of them.
Emulator: status 200, but the offering set carries extra rows for zone ids the recording does not list, consistently the high-numbered zone ids of the Region. Examples from the replay: for m5dn the response adds nine extra rows (m5dn.large/xlarge/2xlarge/4xlarge/8xlarge/12xlarge/16xlarge/24xlarge/metal) all at location 'usw2-az4' where the recording ends the set; vt1 adds nine extra rows spanning usw2-az2, usw2-az3 and usw2-az4; x8aedz adds its whole family again at usw2-az3 and usw2-az4; x8g, x2idn, u-6tb1, mac2-m2, p6-b300 and p3dn each add their family at usw2-az4 (p6-b300 also at usw2-az3). The emulator is cross-producting the family against every zone id it knows instead of using the recorded membership.
Why: a client that picks a subnet/zone for a capacity request reads this call to decide where a type can be launched. Against the emulator it is told a type is offered in a zone where AWS offers none, so it places a subnet or an ASG zone list that AWS would reject at launch time with Unsupported/InsufficientInstanceCapacity — the failure surfaces far from the call that caused it. Fleet and Auto Scaling zone-selection logic exercised against the emulator is validated on offerings that do not exist.
Fix: the EC2 instance-type catalog's offering projection behind the DescribeInstanceTypeOfferings handler — the per-(instance type, zone) membership table it reads for locationType 'availability-zone-id', which must restrict each family to the zone ids that actually offer it rather than emitting the full zone cross-product.
Traces: ec2-catalog-describe-instance-type-offerings-az-id-m5dn#task#1 (cluster of 7 fixtures: m5dn, m5n, m8azn, r5b, r5n, x9g, x9gd), -mac2-m2#task#1 (cluster of 8: mac2-m2, mac2-m2pro, p4de, u-3tb1, u7i-12tb, u7i-6tb, u7i-8tb, u7in-16tb), -p6-b300#task#1, -u-6tb1#task#1 (with x1), -vt1#task#1, -x2idn#task#1, -x8aedz#task#1, -x8g#task#1, all at step task#1.

Cause 2 of 2: an offering that IS served is placed in the wrong availability-zone id.
AWS: same model binding as cause 1; InstanceTypeOffering.location carries the zone id (usw2-azN form in this Region) that offers the type, and the recording fixes which ids those are for a filtered family — recorded behavior only, since the model types Location as a plain string.
Emulator: status 200 with the right instanceType and locationType but the wrong location value, and the error is not a constant offset: mac-m4max.metal is served at usw2-az1 and usw2-az2 where the recording has usw2-az3 and usw2-az4; p5en.48xlarge is served at usw2-az1 where the recording has usw2-az2; p6-b200.48xlarge is served at usw2-az3 where the recording has usw2-az2; mac2-m1ultra.metal is served at usw2-az2 where the recording has usw2-az1; p3dn.24xlarge is served at usw2-az2 where the recording has usw2-az3. On r5d and trn1 the mis-placement also changes which row occupies which index (r5d index 34 is r5d.metal at usw2-az4 where the recording has r5d.16xlarge at usw2-az2; trn1 serves trn1.2xlarge and trn1.32xlarge at usw2-az2/usw2-az3 where the recording has usw2-az1 and usw2-az4), i.e. the set is generated by walking zones the type is not offered in rather than by looking the membership up.
Why: for the scarce families this affects (mac*, p3dn, p5en, p6-b200, trn1, r5d) the zone id IS the whole answer — a client asks precisely because the type exists in only one or two zones. Being handed the wrong zone id sends every downstream placement (subnet selection, capacity reservation zone, Dedicated Host zone) to a zone that cannot host the instance, and a client that caches this mapping keeps making that mistake.
Fix: the same catalog projection as cause 1 — the zone-id assignment for each offering row, which must come from the stored per-type membership instead of positional enumeration of the Region's zone ids.
Traces: ec2-catalog-describe-instance-type-offerings-az-id-mac-m4max#task#1, -mac2-m1ultra#task#1, -p3dn#task#1 (with u7in-32tb), -p5en#task#1, -p6-b200#task#1, -r5d#task#1, -trn1#task#1, all at step task#1.

Related open issues that do NOT cover these: 20261117T184012Z-cloudformation-ec2-6-net-new-causes-on-cloudformation-ec2-stacks.md reports DescribeInstanceTypeOfferings returning an EMPTY set from a CloudFormation stack context, not wrong zone membership on a direct read; 20261228T103709Z-ec2-published-catalog-reads-diverge-describefpgaimages-refuses-with.md and the DescribeInstanceTypes hardware-facts issues (20261231T022702Z, 20261230T143459Z, 20261227T074755Z) concern other catalog reads and per-type hardware attributes. None of these 15 clusters is reported owned by an open issue.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; all steps below answered HTTP 200 on both sides, so every difference is in the served offering rows.

Cause 1 (extra zone rows):
- ec2-catalog-describe-instance-type-offerings-az-id-m5dn#task#1 — $.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item[27..35]: extra (expected None, got {'instanceType': 'm5dn.12xlarge'...'m5dn.xlarge', 'locationType': 'availability-zone-id', 'location': 'usw2-az4'}); 7 affected fixtures (m5dn, m5n, m8azn, r5b, r5n, x9g, x9gd).
- ec2-catalog-describe-instance-type-offerings-az-id-vt1#task#1 — item[3..11] extra: vt1.24xlarge/3xlarge/6xlarge at usw2-az2, usw2-az3 and usw2-az4.
- ec2-catalog-describe-instance-type-offerings-az-id-x8aedz#task#1 — item[16..31] extra: the x8aedz family repeated at usw2-az3 and usw2-az4.
- ec2-catalog-describe-instance-type-offerings-az-id-x8g#task#1 — item[36..47] extra: the x8g family at usw2-az4.
- ec2-catalog-describe-instance-type-offerings-az-id-x2idn#task#1 — item[12..15] extra at usw2-az4.
- ec2-catalog-describe-instance-type-offerings-az-id-u-6tb1#task#1 — item[6..7] extra at usw2-az4 (also x1).
- ec2-catalog-describe-instance-type-offerings-az-id-mac2-m2#task#1 — item[3] extra at usw2-az4; 8 affected fixtures (mac2-m2, mac2-m2pro, p4de, u-3tb1, u7i-12tb, u7i-6tb, u7i-8tb, u7in-16tb).
- ec2-catalog-describe-instance-type-offerings-az-id-p6-b300#task#1 — item[2..3] extra at usw2-az3 and usw2-az4.

Cause 2 (wrong zone id):
- ec2-catalog-describe-instance-type-offerings-az-id-mac-m4max#task#1 — item[0] expected {'mac-m4max.metal','usw2-az3'}, got {'mac-m4max.metal','usw2-az1'}; item[1] expected usw2-az4, got usw2-az2.
- ec2-catalog-describe-instance-type-offerings-az-id-p5en#task#1 — item[0] expected p5en.48xlarge at usw2-az2, got usw2-az1.
- ec2-catalog-describe-instance-type-offerings-az-id-p6-b200#task#1 — item[2] expected p6-b200.48xlarge at usw2-az2, got usw2-az3.
- ec2-catalog-describe-instance-type-offerings-az-id-mac2-m1ultra#task#1 — item[1] expected mac2-m1ultra.metal at usw2-az1, got usw2-az2.
- ec2-catalog-describe-instance-type-offerings-az-id-p3dn#task#1 — item[1] expected p3dn.24xlarge at usw2-az3, got usw2-az2; item[3] extra at usw2-az4 (also u7in-32tb).
- ec2-catalog-describe-instance-type-offerings-az-id-r5d#task#1 — item[34] expected {'r5d.16xlarge','usw2-az2'}, got {'r5d.metal','usw2-az4'}.
- ec2-catalog-describe-instance-type-offerings-az-id-trn1#task#1 — item[2] expected trn1.32xlarge at usw2-az1, got trn1.2xlarge at usw2-az2; item[3] expected trn1.2xlarge at usw2-az4, got trn1.32xlarge at usw2-az2; item[4..5] extra at usw2-az3.

The zone ids quoted are this Region's recorded zone ids and are examples of the membership rule, not the requirement itself: the requirement is that a row exists for exactly the (instanceType, zone-id) pairs the zone offers.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-catalog-describe-instance-type-offerings-az-id-m5dn at step task#1: DescribeInstanceTypeOfferings with LocationType=availability-zone-id and a Filter selecting the m5dn family.
4. Compare instanceTypeOfferingSet against the recording: the emulator appends a full copy of the family at the Region's last zone id (cause 1).
5. Repeat for ec2-catalog-describe-instance-type-offerings-az-id-mac-m4max, -p5en, -p6-b200, -mac2-m1ultra, -p3dn, -r5d and -trn1 at step task#1: the rows that are served carry the wrong location zone id (cause 2).
6. Repeat for -vt1, -x8aedz, -x8g, -x2idn, -u-6tb1, -mac2-m2 and -p6-b300 at step task#1 for further instances of cause 1.
