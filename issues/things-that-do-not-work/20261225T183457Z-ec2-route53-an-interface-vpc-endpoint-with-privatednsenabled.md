Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__route53.endpoint-private-dns-toggle-removes-and-restores-the-vpc-service-zones ec2__route53.service-owned-endpoint-zone-reads-rejected-with-access-denied
Issue-Key: ec2__route53.endpoint-private-dns-toggle-removes-and-restores-the-vpc-service-zones|_poll#23|AssertionError|raise AssertionError(f"{what} not reached after {cap:.0f} s; last read {value!r}")
Issue-Key: ec2__route53.service-owned-endpoint-zone-reads-rejected-with-access-denied|_poll#28|AssertionError|raise AssertionError(f"{what} not reached after {cap:.0f} s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 13fcec9d5702e9630c8daa72de7d8a4490f1b0c2

# ec2__route53: an interface VPC endpoint with PrivateDnsEnabled=true never produces a service-owned (vpce.amazonaws.com) private hosted zone, so ListHostedZonesByVPC lists none for the VPC

> _Note: this issue was identified against the code base at commit `13fcec9d5702e9630c8daa72de7d8a4490f1b0c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZonesByVPC

## Description
Cause 1 of 1: creating an interface VPC endpoint with PrivateDnsEnabled=true does not create — or does not associate with the endpoint's VPC — the private hosted zone AWS creates for the service's private DNS name, so Route 53's ListHostedZonesByVPC answers with no service-owned zone for that VPC at all.

AWS: when an interface endpoint for an AWS service is created with PrivateDnsEnabled=true, PrivateLink creates one private hosted zone per private DNS name the service publishes (the names DescribeVpcEndpointServices reports in ServiceDetails[].PrivateDnsNames / PrivateDnsName, e.g. the regional service name for the endpoint's service) and associates it with the endpoint's VPC. Smithy (route53): ListHostedZonesByVPC takes VPCId + VPCRegion and returns HostedZoneSummaries, a required list of HostedZoneSummary{HostedZoneId (required), Name (required), Owner (required)}; HostedZoneOwner.OwningService is documented as "an abbreviation that identifies the service" when "an Amazon Web Services service uses its own account to create a hosted zone and associate the specified VPC with that hosted zone" — for PrivateLink endpoint zones that value is vpce.amazonaws.com, and OwningAccount is then absent. So after the endpoint settles to available, ListHostedZonesByVPC(VPCId=<the endpoint's VPC>, VPCRegion=<region>) must list one summary per private DNS name, each with Name = "<private DNS name>." (trailing dot), a HostedZoneId matching ^Z[A-Z0-9]+$ and distinct from any caller-created zone, and Owner exactly {"OwningService": "vpce.amazonaws.com"}. Turning private DNS off (ModifyVpcEndpoint PrivateDnsEnabled=false) must remove those summaries from the VPC's list; turning it back on must relist the same set.

Emulator: the endpoint is created and settles available, but ListHostedZonesByVPC for its VPC returns a HostedZoneSummaries list containing no entry whose Owner.OwningService is vpce.amazonaws.com — the service-owned zone set read back is empty ({}) for the whole polling window. Replay output: "service-owned zones listed with private DNS on not reached after 5 s; last read {}" and "a service-owned zone named 'sqs.us-west-2.amazonaws.com.' not reached after 5 s; last read {}" (the zone name is derived from the request's service name and region, not a literal requirement).

Why: a client that relies on PrivateLink private DNS cannot discover the zone PrivateLink manages for its VPC. Nothing proves private DNS is actually in effect for the endpoint, the private-DNS on/off lifecycle is unobservable (no zones to remove or restore), and the downstream contract that reads of a service-owned zone are refused — GetHostedZone and ListResourceRecordSets on it answering AccessDenied with a message of the form "User: <caller principal ARN> is not authorized to access this resource" (fixed tail " is not authorized to access this resource"; the principal is taken from the request's credentials) — can never be reached, because no service-owned zone id is ever published to call them with. The caller's own private zone in the same VPC still reads back, so the gap is specifically the service-owned zone.

Fix: the CreateVpcEndpoint / ModifyVpcEndpoint handler and its state for interface endpoints must mint a private hosted zone owned by the service (OwningService = vpce.amazonaws.com, no OwningAccount) for each of the service's private DNS names and associate/disassociate it with the endpoint's VPC as PrivateDnsEnabled is toggled; route53's ListHostedZonesByVPC projection must include service-owned associations, and the GetHostedZone / ListResourceRecordSets authorization path must refuse reads of a service-owned zone with AccessDenied.

Traces: ec2__route53.endpoint-private-dns-toggle-removes-and-restores-the-vpc-service-zones, ec2__route53.service-owned-endpoint-zone-reads-rejected-with-access-denied (both mismatch, both stop at the same empty service-owned zone read).

## Evidence
Expected (AWS): after CreateVpcEndpoint(VpcEndpointType=Interface, ServiceName=com.amazonaws.<region>.<service>, PrivateDnsEnabled=true) settles available, ListHostedZonesByVPC(VPCId=<vpc>, VPCRegion=<region>) returns HostedZoneSummaries including one entry per private DNS name of the service, each {Name: "<private-dns-name>.", HostedZoneId: "Z...", Owner: {OwningService: "vpce.amazonaws.com"}}. With PrivateDnsEnabled=false those entries are absent; re-enabling relists the same set. GetHostedZone/ListResourceRecordSets on such a zone id are refused with Error.Code "AccessDenied" and Error.Message "User: <principal ARN> is not authorized to access this resource".

Actual (emulator): ListHostedZonesByVPC for the endpoint's VPC lists no summary with Owner.OwningService == "vpce.amazonaws.com". Replay assertions:
  AssertionError: service-owned zones listed with private DNS on not reached after 5 s; last read {}
  AssertionError: a service-owned zone named 'sqs.us-west-2.amazonaws.com.' not reached after 5 s; last read {}
The caller-created private zone associated with the same VPC does read back normally, so only the service-owned zone is missing. Because no service-owned zone id exists, the AccessDenied refusal contract is never exercised.

## Steps to Reproduce
1. ec2.describe_vpc_endpoint_services(ServiceNames=['com.amazonaws.<region>.sqs']) and note ServiceDetails[0].PrivateDnsName / PrivateDnsNames.
2. ec2.create_vpc(CidrBlock='10.64.0.0/16'); enable DnsSupport and DnsHostnames; ec2.create_subnet in an available AZ the service offers.
3. ec2.create_vpc_endpoint(VpcEndpointType='Interface', VpcId=<vpc>, ServiceName='com.amazonaws.<region>.sqs', SubnetIds=[<subnet>], PrivateDnsEnabled=True); poll describe_vpc_endpoints until State == 'available'.
4. route53.list_hosted_zones_by_vpc(VPCId=<vpc>, VPCRegion='<region>') and filter HostedZoneSummaries for Owner.OwningService == 'vpce.amazonaws.com' — observed: empty; expected: one summary per private DNS name, Name ending in '.'.
5. ec2.modify_vpc_endpoint(VpcEndpointId=<id>, PrivateDnsEnabled=False), wait for available, relist — the service-owned set must go empty; then PrivateDnsEnabled=True and relist — the same set must come back with Owner == {'OwningService': 'vpce.amazonaws.com'}.
6. With the zone id from step 4, route53.get_hosted_zone(Id=<service zone>) and route53.list_resource_record_sets(HostedZoneId=<service zone>) must each be refused AccessDenied with message 'User: <principal ARN> is not authorized to access this resource'.
