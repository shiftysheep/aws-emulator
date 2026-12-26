Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__route53.endpoint-private-dns-toggle-removes-and-restores-the-vpc-service-zones ec2__route53.service-owned-endpoint-zone-reads-rejected-with-access-denied ec2__route53.resource-named-instance-answers-its-ip-name-and-a-private-zone-cname-to-its-address ec2__route53.vpc-resolver-query-without-recursion-desired-rejected
Issue-Key: ec2__route53.endpoint-private-dns-toggle-removes-and-restores-the-vpc-service-zones|_poll#23|AssertionError|raise AssertionError(f"{what} not reached after {cap:.0f} s; last read {value!r}")
Issue-Key: ec2__route53.service-owned-endpoint-zone-reads-rejected-with-access-denied|_poll#28|AssertionError|raise AssertionError(f"{what} not reached after {cap:.0f} s; last read {value!r}")
Issue-Key: ec2__route53.resource-named-instance-answers-its-ip-name-and-a-private-zone-cname-to-its-address|run#24|AssertionError|assert head == instance_id and suffix, (
Issue-Key: ec2__route53.vpc-resolver-query-without-recursion-desired-rejected|run#23|AssertionError|assert (rcode, answers) == (5, []), (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# ec2__route53: 3 net-new causes — interface-endpoint service-owned hosted zones are never listed for a VPC, resource-name hostnames are ignored, and the VPC Resolver answers a query with RD clear

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZonesByVPC

## Description
Three net-new root causes under the ec2__route53 heading. Each cause is numbered with its own failing check ids; all three must be closed before submitting.

Cause 1 of 3: an interface VPC endpoint with private DNS contributes no service-owned hosted zone to the VPC, so ListHostedZonesByVPC returns nothing to toggle or to refuse reads on.
AWS: per the privatelink-access-aws-services and ListHostedZonesByVPC references, an interface endpoint created with PrivateDnsEnabled gives the VPC one service-owned private hosted zone per private DNS name of the service (e.g. 'sqs.<region>.amazonaws.com.'), listed by ListHostedZonesByVPC with the owning service in its HostedZoneOwner; turning private DNS off removes those zones from the VPC's list and turning it back on lists one zone per private DNS name again. Those zones belong to the service, so GetHostedZone and ListResourceRecordSets on them are refused with AccessDenied, while the caller's own private zone in the same VPC reads back normally.
Emulator: no such zone ever appears — the checks poll ListHostedZonesByVPC and read {} throughout ("service-owned zones listed with private DNS on not reached after 5 s; last read {}" and "a service-owned zone named 'sqs.us-west-2.amazonaws.com.' not reached after 5 s; last read {}").
Why: a client cannot discover which AWS-service private DNS names its VPC resolves (the documented way to audit PrivateLink DNS), the private-DNS toggle has no observable effect, and the AccessDenied boundary that protects service-owned zones cannot be exercised.
Fix: the interface-endpoint creation path must materialise the service-owned private hosted zone(s) for the endpoint's private DNS names and associate/disassociate them with the VPC as PrivateDnsEnabled changes; Route 53's ListHostedZonesByVPC must report them with their service owner, and GetHostedZone/ListResourceRecordSets must refuse them with AccessDenied.
Traces: ec2__route53.endpoint-private-dns-toggle-removes-and-restores-the-vpc-service-zones, ec2__route53.service-owned-endpoint-zone-reads-rejected-with-access-denied.

Cause 2 of 3: an instance launched with resource-name hostnames still gets an IP-based private DNS name.
AWS: per the hostname-types documentation, an instance launched with PrivateDnsNameOptions.HostnameType=resource-name gets a private DNS name derived from its instance id (<instance-id>.<region>.compute.internal), while still having a private IPv4 address whose IP name resolves to it; a private-zone CNAME to the resource name resolves to the same address.
Emulator: the instance's private DNS name is the IP-based form — 'ip-172-31-0-4.us-west-2.compute.internal' for instance i-03d11474a413e043c — so it does not start with the instance id at all.
Why: a client that selects resource-name hostnames (to get names stable across address changes, and to point records at them) gets the opposite behaviour: the names it publishes in Route 53 are IP-derived, so they break exactly when the address changes.
Fix: the RunInstances/DescribeInstances state for PrivateDnsNameOptions — the private DNS name must be derived from the hostname type the launch requested.
Traces: ec2__route53.resource-named-instance-answers-its-ip-name-and-a-private-zone-cname-to-its-address.

Cause 3 of 3: the VPC Route 53 Resolver answers a non-recursive query instead of refusing it.
AWS: per the Route 53 Resolver documentation the VPC resolver (the .2 address) serves recursive queries only: with the RD bit set it answers a private hosted zone record, and the same query with RD clear is REFUSED — RCODE 5 (REFUSED) with no answer records.
Emulator: with RD clear the resolver answers RCODE 0 with the record, [(1, '198.51.100.23')] — i.e. it ignores the Recursion Desired bit entirely.
Why: a client probing the resolver's behaviour (or any resolver library that sends RD=0 to detect an authoritative server) is told the VPC resolver is authoritative for the name; code that distinguishes authoritative from recursive answers by this refusal gets the wrong classification.
Fix: the VPC resolver's DNS request handling — a query with RD clear must be answered REFUSED (RCODE 5) with no answer section.
Traces: ec2__route53.vpc-resolver-query-without-recursion-desired-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading ec2__route53: 4/8 passed, all four failing checks net-new (no ALREADY FILED / OWNED marker).

Cause 1 — "AssertionError: service-owned zones listed with private DNS on not reached after 5 s; last read {}" (the private-DNS toggle check) and "AssertionError: a service-owned zone named 'sqs.us-west-2.amazonaws.com.' not reached after 5 s; last read {}" (the AccessDenied check); both poll ListHostedZonesByVPC and never see a zone.
Cause 2 — "AssertionError: a resource-name instance's private DNS name 'ip-172-31-0-4.us-west-2.compute.internal' does not start with its own id 'i-03d11474a413e043c'".
Cause 3 — "AssertionError: with RD clear the resolver answered rcode 0 and [(1, '198.51.100.23')], not REFUSED (5) with no answer" (the same query with RD set is answered correctly, so only the RD handling diverges).

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### ec2__route53'.
3. Cause 1: create a VPC and an interface endpoint for a service with private DNS enabled, then call Route 53 ListHostedZonesByVPC — one service-owned zone per private DNS name (e.g. 'sqs.<region>.amazonaws.com.') must be listed with its service owner; toggle PrivateDnsEnabled off and on and watch the list lose and regain them; GetHostedZone and ListResourceRecordSets on such a zone must be refused AccessDenied while the caller's own private zone in the VPC reads back.
4. Cause 2: RunInstances with PrivateDnsNameOptions.HostnameType='resource-name' and read the instance's PrivateDnsName — it must begin with the instance id; also resolve the IP name and a private-zone CNAME to the resource name.
5. Cause 3: from inside the VPC send a DNS query for a private hosted zone record with the RD bit CLEAR — the resolver must answer RCODE 5 (REFUSED) with no answer records; with RD set it must answer the record.
