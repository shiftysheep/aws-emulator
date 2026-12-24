Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata|_ask#9|Timeout|ctx.dns_exchange(message, reply, vantage="function", service="route53")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: fc7f829c1eb156447754ec49457d7e3f72d27023

# route53: an EDNS0-client-subnet query against CIDR-routed (IP-based) record sets is never answered, so neither the authoritative NODATA for a subnet in no location nor the '*' default-record fallback is served

> _Note: this issue was identified against the code base at commit `fc7f829c1eb156447754ec49457d7e3f72d27023`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
One net-new root cause in service route53, in the authoritative DNS answer-synthesis path for resource record sets carrying a CidrRoutingConfig (IP-based routing).

OVERLAP NOTE (read first): three open issues touch this feature area — 20261218T114805Z-route53-ip-based-cidr-routing-never-answers-an.md, 20261218T065153Z-route53-2-net-new-causes-the-ip-based.md and 20261216T221208Z-route53-5-net-new-causes-tlsa-geoproximity-cidr.md (its CIDR cause). None of them gates THIS check: the suite did not mark route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata as OWNED on this run, so no stored replay key binds it and a fixer closing those issues would never re-replay it. Fix it together with them if they are still open; this entry exists so this check's behaviour is not lost.

Cause 1 of 1: a DNS query carrying an EDNS0 client-subnet option for a name whose record sets are CIDR-routed produces no answer at all — not the in-location answer, not the authoritative NODATA due while no default record exists, and not the '*' default record once one is created.
AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401) — ResourceRecordSet.CidrRoutingConfig is a structure with required CollectionId (UUID, pattern ^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$) and required LocationName (@length 1..16, pattern ^[0-9A-Za-z_\-\*]+$), documented as "A LocationName with an asterisk \"*\" can be used to create a default CIDR record. CollectionId is still required for default record." ChangeResourceRecordSets is POST /2013-04-01/hostedzone/{HostedZoneId}/rrset returning 200 with a ChangeInfo that reaches INSYNC. Per the IP-based routing policy documentation, the query is answered from the record set whose location's CIDR block contains the client subnet, so: (a) a client subnet inside a mapped location gets that location's record — RCODE 0 (NOERROR), AA set, the record's data in the answer section; (b) a client subnet in no mapped location, while no record set with LocationName '*' exists at that name and type, gets an authoritative NODATA — RCODE 0 (NOERROR), AA set, an EMPTY answer section and the zone apex SOA (type 6) as the single authority record (never NXDOMAIN, never a sibling location's data, never silence); (c) after a record set with LocationName '*' is created at the same name and type, that same outside client subnet is answered with the default record's data (NOERROR, AA) and carries no negative-answer SOA; (d) adding the default does not change the answer a mapped subnet gets. The apex, collection name, location names and addresses are fixture values, not part of the requirement.
Emulator: recorded behavior only — the whole check is consumed by the harness budget ("Error: Check timed out after 60.0s") with no DNS reply recorded. The check wedges in its first graded poll loop, whose own budget (150 s) exceeds the harness cap, so the emulator produced no in-location answer, no NODATA and no default answer. There is no HTTP status, error code or error message to quote: the authoritative responder simply does not answer the EDNS0-client-subnet query.
Why: a client that builds IP-based record sets observes none of the policy against the emulator. In particular, code written against real Route 53 relies on the NOERROR+AA+empty-answer+apex-SOA NODATA to learn that the name exists but has no data for this client — with silence instead, a resolver retries and eventually times out (exactly as this check does) rather than failing fast, and the documented '*' fallback used to serve clients outside every mapped block never takes effect.
Fix: the authoritative DNS answer-synthesis path for ResourceRecordSets carrying a CidrRoutingConfig — EDNS0 client-subnet option parsing, location lookup against the CIDR collection's blocks (a location matches when its block contains the client subnet), the LocationName '*' default fallback, and the NOERROR+AA+empty-answer+apex-SOA NODATA built when neither a location nor a default matches. Also whatever in that path or in the control-plane setup it depends on (CreateCidrCollection/ChangeCidrCollection, the ChangeResourceRecordSets batch reaching INSYNC, or the zone's advertised name servers becoming answerable) never settles inside the check budget.
Traces: route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 242/352 passed (68.8%), 80 mismatched, 30 errored, 0 skipped, 0 unloadable, bootstrap_signal=false. Service route53: 203/256 (79%), 53 failing checks, of which 52 are marked OWNED/ALREADY FILED and this 1 is net-new on this run.

Check route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata, verdict [mismatch], detail: "Error: Check timed out after 60.0s". No HTTP response and no DNS reply were recorded.

What the check does: CreateCidrCollection plus ChangeCidrCollection defining two locations ('east' = 192.0.2.0/24 and 'west' = 198.51.100.0/24, RFC 5737 documentation blocks); CreateHostedZone for a public apex; ChangeResourceRecordSets CREATE of two A record sets at edge.<apex>, each with TTL 30, a SetIdentifier and CidrRoutingConfig {CollectionId: <collection>, LocationName: 'east'|'west'}, polling GetChange until INSYNC; then it forwards A queries (recursion off, EDNS0 client-subnet option) to a name server from the zone's DelegationSet through a Lambda relay and decodes the raw replies.

Expected, in order: (a) client subnet 192.0.2.0/24 is answered with the east record (A == [203.0.113.21], AA set, RCODE 0); (b) client subnet 203.0.113.0/24, which lies in no location, yields rcode 0, aa True, an empty answer list and authority == [(<apex>, 6)] — the apex SOA only; (c) client subnet 198.51.100.0/24 still gets the west record; (d) after creating a third A record set at the same name with CidrRoutingConfig LocationName '*' and value 203.0.113.23, the 203.0.113.0/24 query is answered with that default (AA, RCODE 0, no apex-SOA authority row) while 192.0.2.0/24 still gets the east record.

Observed: the run is killed at the 60 s harness cap inside the (a) poll loop (its own budget is 150 s), i.e. the emulator had produced no answer at all; steps (b), (c) and (d) were never reached. The check is tagged plane:data / dp:native — it grades the DNS answers themselves, which the emulator is the party that must serve. This is not a missing runner tool, not a TLS or name-resolution failure of the runner, and not an assertion on an account-specific or per-run value.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and read the failures under '### route53'.
3. CreateCidrCollection with a unique Name and CallerReference, then ChangeCidrCollection with Changes=[{LocationName: 'east', Action: 'PUT', CidrList: ['192.0.2.0/24']}, {LocationName: 'west', Action: 'PUT', CidrList: ['198.51.100.0/24']}].
4. CreateHostedZone for a public apex (PrivateZone false) and note DelegationSet.NameServers.
5. ChangeResourceRecordSets CREATE two A record sets at edge.<apex>, TTL 30, distinct SetIdentifiers, CidrRoutingConfig {CollectionId: <collection id>, LocationName: 'east'} with value 203.0.113.21 and LocationName 'west' with value 203.0.113.22; poll GetChange until Status is INSYNC.
6. Send a DNS A query for edge.<apex> with recursion off and an EDNS0 client-subnet option for 192.0.2.0/24 to one of the zone's advertised name servers: it must be answered with 203.0.113.21 (RCODE 0, AA set) well inside the 60 s check budget.
7. Send the same query with client subnet 203.0.113.0/24, which lies in no location: it must come back RCODE 0 (NOERROR), AA set, zero answer records, with the zone apex SOA (type 6) as the only authority record — not NXDOMAIN, not a sibling location's address, and not silence.
8. Re-send with client subnet 198.51.100.0/24 and confirm it still gets 203.0.113.22.
9. ChangeResourceRecordSets CREATE a third A record set at the same name and type with CidrRoutingConfig LocationName '*' and value 203.0.113.23; wait for INSYNC and re-send the 203.0.113.0/24 query: it must now answer 203.0.113.23 (AA, RCODE 0, no apex-SOA authority row), while the 192.0.2.0/24 query still answers 203.0.113.21.
10. Confirm the authoritative responder answers EDNS0-client-subnet queries for CidrRoutingConfig record sets at all, instead of leaving the query unanswered until the check budget expires.
