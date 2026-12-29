Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-fpga-images
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-fpga-images ec2-catalog-describe-instance-type-offerings-az-id-dl2q ec2-catalog-describe-instance-type-offerings-az-id-p5e ec2-catalog-describe-instance-type-offerings-az-id-p7-rubin ec2-catalog-describe-instance-type-offerings-az-id-trn1n ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-vpc-endpoint-services
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeFpgaImages|2xx->4xx|$.DescribeFpgaImagesResponse
Issue-Key: ec2|DescribeFpgaImages|2xx->4xx|status
Issue-Key: ec2|DescribeInstanceTypeOfferings|2xx->2xx|$.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.12xlarge"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.16xlarge"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.2xlarge"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.4xlarge"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.xlarge"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[*].privateDnsName
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[*].privateDnsNameSet.item.privateDnsName
Issue-Related: 20261221T111651Z-ec2-describeinstancetypes-catalog-rows-diverge-from-published-instance.md
Issue-Related: 20261221T235205Z-ec2-describevpcendpointservices-announces-127-0-0-1-base.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: def61fb5080a8d85df7bed64fb27e3b8d11882a0

# ec2 published-catalog reads diverge: DescribeFpgaImages refuses with 400 and three catalog describes serve authored rows

> _Note: this issue was identified against the code base at commit `def61fb5080a8d85df7bed64fb27e3b8d11882a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFpgaImages

## Description
4 causes. Every one is an EC2 read-only catalog describe: the operation answers from the emulator's own published-catalog tables rather than from the catalog AWS serves, so a client that reads the catalog to decide what it may launch or connect to is told something AWS does not say. These are the only net-new wire divergences in the replay for ec2 that are not already owned by an open issue or blocked by an unimplemented operation.

Cause 1 of 4: DescribeFpgaImages refuses the published-AFI catalog read with HTTP 400 (fixture ec2-catalog-describe-fpga-images, step task#1; the same refusal repeats on task#2, task#3 and task#4 of that fixture).
AWS: Smithy: DescribeFpgaImages -> DescribeFpgaImagesResult{FpgaImages: FpgaImageList (xmlName fpgaImageSet), NextToken}; the operation models NO errors, and its doc is "Describes the Amazon FPGA Images (AFIs) available to you. These include public AFIs, private AFIs that you own, and AFIs owned by other Amazon Web Services accounts for which you have load permissions." The recording shows AWS answering HTTP 200 with a DescribeFpgaImagesResponse whose fpgaImageSet carries the public Amazon-owned AFI rows (ownerAlias 'amazon', ownerId 095707098027, rows such as dram_dma_1.3.0 / cl_hellow_world_04151701 / hello_world_1.3.0, each with pciId, shellVersion, state.code 'available', createTime and updateTime). A request naming an owner alias or an AFI id that the public catalog holds is answered, not refused.
Emulator: the request is refused with HTTP 400 and an EC2 error document; no DescribeFpgaImagesResponse is emitted at all ($.DescribeFpgaImagesResponse: missing, got None). The cluster's detail is clipped before the error body, so the emitted Code/Message are not captured in the replay record — re-replaying the fixture surfaces them. From the handler's own refusal paths the likely origin is the AFI-id resolution guard (describe_fpga_images.rs `unresolvable_fpga_image_id`, HTTP 400 InvalidFpgaImageID.Malformed) firing because the published AFI catalog the request reads is not in the store. Hypothesis: the store never holds the published rows `insert_published_fpga_images` is documented to seed, so every id in the recorded request resolves to nothing and is refused instead of reported.
Why: a client enumerating the AFIs available to it gets a hard 400 where AWS returns the catalog, so AFI discovery (and anything that selects a shell version or AGFI from it) cannot run at all against the emulator. A 400 is also not a modelled outcome of this operation, so SDK clients surface it as an unexpected client error rather than as an empty/short catalog.
Fix: the DescribeFpgaImages handler and the published-AFI catalog it reads — the AFI rows the store is seeded with, and the id/owner resolution that refuses before reporting.
Traces: ec2-catalog-describe-fpga-images#task#1 (representative, cluster of 4: task#1, task#2, task#3, task#4), expected 200, got 400.

Cause 2 of 4: DescribeInstanceTypeOfferings reports an availability-zone-id offering row for every AZ in the Region instead of only the AZs that offer the instance type (fixture ec2-catalog-describe-instance-type-offerings-az-id-dl2q, step task#1).
AWS: Smithy: DescribeInstanceTypeOfferings{LocationType, Filters, MaxResults, NextToken} -> InstanceTypeOfferingsList (xmlName instanceTypeOfferingSet) of InstanceTypeOffering{InstanceType, LocationType, Location}; InstanceTypeOffering.Location is documented as "The identifier for the location. This depends on the location type." Recorded behavior: with LocationType=availability-zone-id, AWS returns one offering per AZ that actually offers the type — for dl2q.24xlarge in us-west-2 that is the single row {instanceType dl2q.24xlarge, locationType availability-zone-id, location usw2-az4}.
Emulator: returns four rows, one per AZ id in the Region (usw2-az1, usw2-az2, usw2-az3, usw2-az4), i.e. the offering set is the cross-product of the requested type with every AZ rather than the type's real per-AZ availability. The same divergence is recorded for p5e, p7-rubin and trn1n in the sibling fixtures of this cluster.
Why: a client that picks a subnet/AZ from this call for a capacity-constrained accelerator type is told the type is offered in AZs where AWS does not offer it, so the launch it derives would be refused by real EC2 (Unsupported) while it succeeds against the emulator.
Fix: the DescribeInstanceTypeOfferings handler's per-AZ offering catalog (the table that maps instance type -> offering locations), not its filter plumbing. Open issue 20261227T074755Z-ec2-describeinstancetypeofferings-availability-zone-id-rows-wrong-for.md reports the same class of defect for the c4..h1 families; it does not carry this cluster's replay key, so this is filed separately.
Traces: ec2-catalog-describe-instance-type-offerings-az-id-dl2q#task#1 (representative; cluster also covers ...-p5e#task#1, ...-p7-rubin#task#1, ...-trn1n#task#1), expected 200, got 200 with a 4-row instanceTypeOfferingSet.

Cause 3 of 4: DescribeInstanceTypes reports defaulted hardware attributes for the g4dn family (fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#7).
AWS: Smithy: DescribeInstanceTypes -> InstanceTypeInfoList; EfaInfo "Describes the Elastic Fabric Adapters for the instance type" with MaximumEfaInterfaces, NitroTpmInfo "Describes the supported NitroTPM versions for the instance type" with SupportedVersions, plus EbsInfo.MaximumEbsAttachments and NetworkInfo.NetworkCards[].InterfaceTypes. Recorded behavior: g4dn rows carry ebsInfo.maximumEbsAttachments 25; g4dn.16xlarge and g4dn.metal carry networkInfo.efaSupported 'true' with efaInfo.maximumEfaInterfaces 1 and interfaceTypeSet ['interface','efa','efa-only']; g4dn rows carry nitroTpmSupport 'supported' with nitroTpmInfo.supportedVersions ['2.0'].
Emulator: serves maximumEbsAttachments 26 for every g4dn row, efaSupported 'false' with efaInfo omitted entirely, interfaceTypeSet collapsed to the single value 'interface', nitroTpmSupport 'unsupported' with nitroTpmInfo omitted, and a wrong networkCards.defaultEnaQueueCountPerInterface on g4dn.2xlarge — i.e. the family's rows are synthesized from a generic default template instead of the published hardware catalog.
Why: a client that sizes EBS attachments, selects an EFA-capable type for an HPC/ML placement group, or gates on NitroTPM support reads the opposite of AWS's answer: EFA- and NitroTPM-dependent provisioning is reported impossible on types that support it, and one more EBS volume is reported attachable than the type allows.
Fix: the DescribeInstanceTypes instance-type catalog rows for the g4dn family (the static hardware table), not the serializer. Open issues 20261224T201502Z-ec2-describeinstancetypes-catalog-rows-diverge-for-the-m6a.md, 20261224T201502Z-ec2-describeinstancetypes-catalog-rows-for-the-t9g-trn1.md and 20261227T074755Z-ec2-describeinstancetypes-hardware-attributes-diverge-for-c8a-t2.md report the same defect for other families and do not carry this cluster's replay key.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#7, expected 200, got 200 with defaulted g4dn rows.

Cause 4 of 4: DescribeVpcEndpointServices serves an incomplete, rewritten VPC endpoint service catalog (fixture ec2-catalog-describe-vpc-endpoint-services, step task#4 representative).
AWS: Smithy: DescribeVpcEndpointServices -> {ServiceNames (serviceNameSet), ServiceDetails (serviceDetailSet), NextToken}; each ServiceDetail carries BaseEndpointDnsNames and PrivateDnsNames. Recorded behavior: every interface service row carries baseEndpointDnsNameSet of the form <service>.<region>.vpce.amazonaws.com (e.g. kafka-api.us-west-2.vpce.amazonaws.com, access-analyzer.us-west-2.vpce.amazonaws.com), and privateDnsNameSet lists EVERY private DNS name of the service including the FIPS spellings (for com.amazonaws.us-west-2.b2bi: b2bi.us-west-2.amazonaws.com, b2bi.us-west-2.api.aws, b2bi-fips.us-west-2.amazonaws.com, b2bi-fips.us-west-2.api.aws). The recorded serviceDetailSet/serviceNameSet also contain many more services than the emulator publishes.
Emulator: privateDnsNameSet is truncated to the non-FIPS names (the -fips.* entries are absent), whole serviceDetail rows and serviceNameSet entries are absent (the replay reports serviceDetailSet.item[23]..item[64] and dozens of serviceNameSet entries as missing), and baseEndpointDnsNameSet is rewritten to the emulator's own address ('127.0.0.1'). Per-row serviceId values are generated and the emulator's listening address are environment values, NOT requirements — the requirement here is the CONTENT of the catalog: the set of services published, and each row's full privateDnsNameSet including its FIPS names.
Why: a client that resolves which interface endpoint to create, or that asserts a service is reachable over a FIPS private DNS name, is told the service does not exist or has no FIPS endpoint, so endpoint-creation flows driven off this catalog pick the wrong service name or give up.
Fix: the DescribeVpcEndpointServices handler's published endpoint-service catalog in state (the per-service row set and each row's private DNS name list). Open issue 20261225T212835Z-ec2-2-net-new-causes-the-com-amazonaws.md reports one absent row (com.amazonaws.<region>.acm) of the same catalog and does not carry these clusters' replay keys.
Traces: ec2-catalog-describe-vpc-endpoint-services#task#4 (representative), #task#15, #task#16. NOTE FOR THE FIXER: this cause reproduces on 22 separate replay clusters, one per serviceDetailSet-bearing step of fixture ec2-catalog-describe-vpc-endpoint-services (replay divergence indices 151-180), not only on the three steps named above — re-replay the WHOLE fixture, not just those steps, before closing this cause.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 7335 steps, 6368 passed, 938 mismatched, score 86.8%, emulator_up=true (health 200, data listener accepts), bootstrap_signal=false.

Cause 1 — fixture ec2-catalog-describe-fpga-images, step task#1 (affected 4: task#1..task#4), operation DescribeFpgaImages:
  expected status 200, actual status 400
  $.DescribeFpgaImagesResponse: missing (expected {'requestId': '<shaped-not-asserted>', 'fpgaImageSet': {'item': [{'fpgaImageId': 'afi-0ed14ad89247ad120', 'fpgaImageGlobalId': 'agfi-02948a33d1a0e9665', 'name': 'dram_dma_1.3.0', 'description': 'Dram DMA AFI', 'ownerAlias': 'amazon', 'ownerId': '095707098027', 'public': 'true', 'shellVersion': '0x071417d3', 'state': {'code': 'available'}, ...}, ...]}}, got None)

Cause 2 — fixture ec2-catalog-describe-instance-type-offerings-az-id-dl2q, step task#1 (affected 4, one per instance family: dl2q, p5e, p7-rubin, trn1n), operation DescribeInstanceTypeOfferings:
  expected status 200, actual status 200
  $.DescribeInstanceTypeOfferingsResponse.instanceTypeOfferingSet.item: type_mismatch (expected {'instanceType': 'dl2q.24xlarge', 'location': 'usw2-az4', 'locationType': 'availability-zone-id'}, got [{'instanceType': 'dl2q.24xlarge', 'locationType': 'availability-zone-id', 'location': 'usw2-az1'}, {... 'usw2-az2'}, {... 'usw2-az3'}, {... 'usw2-az4'}])

Cause 3 — fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#7, operation DescribeInstanceTypes:
  expected status 200, actual status 200
  item[instanceType="g4dn.16xlarge"].ebsInfo.maximumEbsAttachments: expected '25', got '26'
  item[instanceType="g4dn.16xlarge"].networkInfo.efaInfo: missing (expected {'maximumEfaInterfaces': '1'}, got None)
  item[instanceType="g4dn.16xlarge"].networkInfo.efaSupported: expected 'true', got 'false'
  item[instanceType="g4dn.16xlarge"].networkInfo.networkCards.item.interfaceTypeSet.item: expected ['interface', 'efa', 'efa-only'], got 'interface'
  item[instanceType="g4dn.16xlarge"].nitroTpmInfo: missing (expected {'supportedVersions': {'item': '2.0'}}, got None)
  item[instanceType="g4dn.16xlarge"].nitroTpmSupport: expected 'supported', got 'unsupported'
  same for g4dn.metal (efaInfo/efaSupported/interfaceTypeSet) and g4dn.xlarge/.2xlarge/.4xlarge/.8xlarge/.12xlarge (maximumEbsAttachments 25 vs 26, nitroTpmInfo/nitroTpmSupport), plus g4dn.2xlarge networkCards.item.defaultEnaQueueCountPerInterface

Cause 4 — fixture ec2-catalog-describe-vpc-endpoint-services, steps task#4 / task#15 / task#16 (22 clusters total over this fixture), operation DescribeVpcEndpointServices:
  expected status 200, actual status 200
  serviceDetailSet.item[0] (kafka-api): expected baseEndpointDnsNameSet {'item': 'kafka-api.us-west-2.vpce.amazonaws.com'}, got {'item': '127.0.0.1'}
  serviceDetailSet.item[0] (com.amazonaws.us-west-2.b2bi): expected privateDnsNameSet {'item': [{'privateDnsName': 'b2bi.us-west-2.amazonaws.com'}, {'privateDnsName': 'b2bi.us-west-2.api.aws'}, {'privateDnsName': 'b2bi-fips.us-west-2.amazonaws.com'}, {'privateDnsName': 'b2bi-fips.us-west-2.api.aws'}]}, got only the two non-FIPS entries
  serviceDetailSet.item[23] .. item[64] and dozens of serviceNameSet entries: missing (expected a row, got None)

All four clusters report stub_path="" and owned_by=[] in the replay output, i.e. they are net-new and not covered by an existing open issue's replay key.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1: replay fixture ec2-catalog-describe-fpga-images and inspect step task#1 — the DescribeFpgaImages call that AWS answered 200 with the public AFI catalog is answered HTTP 400 with an EC2 error document and no DescribeFpgaImagesResponse. (Repeats on task#2..task#4.)
4. Cause 2: replay fixture ec2-catalog-describe-instance-type-offerings-az-id-dl2q step task#1 — DescribeInstanceTypeOfferings with LocationType=availability-zone-id for dl2q.24xlarge returns four AZ-id rows (usw2-az1..az4) instead of the single usw2-az4 row. Same for the p5e, p7-rubin and trn1n fixtures.
5. Cause 3: replay fixture ec2-catalog-describe-instance-types-c9gd-m5zn step task#7 — compare the g4dn.* rows' ebsInfo.maximumEbsAttachments, networkInfo.efaSupported/efaInfo, networkCards.interfaceTypeSet and nitroTpmSupport/nitroTpmInfo against the recording.
6. Cause 4: replay the WHOLE fixture ec2-catalog-describe-vpc-endpoint-services (steps task#4, task#15, task#16 and every other serviceDetailSet-bearing step) — the serviceDetailSet is short of rows, serviceNameSet is short of entries, and each row's privateDnsNameSet omits the -fips spellings.
