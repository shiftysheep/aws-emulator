Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists|_wait_for#15|Timeout|value = read()
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 9f58d57c07f9c8372b97666a5cacd0a794848403

# route53: IP-based (CIDR) routing never answers an EDNS0-client-subnet query, so neither the authoritative NODATA for a subnet in no location nor the '*' default-record fallback is ever served

> _Note: this issue was identified against the code base at commit `9f58d57c07f9c8372b97666a5cacd0a794848403`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
One net-new root cause in service route53, in the authoritative DNS answer-synthesis path for resource record sets that carry a CidrRoutingConfig (IP-based routing).

OVERLAP NOTE (read first): the open issue 20261218T065153Z-route53-2-net-new-causes-the-ip-based.md describes this same feature area and even lists this check id in its Issue-Trace-Ids, and the open issue 20261216T221208Z-route53-5-net-new-causes-tlsa-geoproximity-cidr.md covers the CIDR area in its Cause 4. Neither gates this check any more: the suite did NOT mark route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists as OWNED on this run, so its stored replay key no longer binds and a fixer closing either issue would not re-replay it. This issue re-grounds the check on its current failure so the behaviour is not lost. Fix it together with those issues if they are still open.

Cause 1 of 1: a query whose EDNS0 client subnet falls in no CIDR location of the collection is never answered — neither with the authoritative NODATA that is due while no default record exists, nor with the '*' default record once one is created; in fact no CIDR-routed answer is served at all.
AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401) — ResourceRecordSet.CidrRoutingConfig, a structure with required CollectionId (UUID, pattern ^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$) and required LocationName (CidrLocationNameDefaultAllowed, @length 1..16, pattern ^[0-9A-Za-z_\-\*]+$), documented as "A LocationName with an asterisk \"*\" can be used to create a default CIDR record. CollectionId is still required for default record." Per the IP-based routing policy documentation (Route53 DeveloperGuide routing-policy-ipbased), a query carrying an EDNS0 client-subnet option is answered from the record set whose location's CIDR block contains that client subnet. The invariants are: (a) a client subnet inside a mapped location is answered with that location's record set — RCODE 0 (NOERROR), AA set, the record's data in the answer section; (b) a client subnet in no mapped location, while the name/type has no LocationName '*' record, gets an authoritative NODATA — RCODE 0 (NOERROR), AA set, an EMPTY answer section, and the zone apex SOA (type 6) as the single authority record, not NXDOMAIN and not a dropped query; (c) once a record set with LocationName '*' is created at the same name and type, that same outside client subnet is answered with the default record's data (NOERROR, AA); (d) the in-location client subnet still gets its own location's record beside the default. The specific collection name, apex, location name and record values are fixture values, not part of the requirement.
Emulator: recorded behavior only — the check is consumed by the whole 60 s harness budget ("Error: Check timed out after 60.0s") with no DNS reply recorded at all. The check wedges in its first graded poll loop (its own budget 120 s for the in-location answer, longer than the harness cap), so the emulator produced neither the in-location answer, nor the NODATA, nor the default answer. No HTTP status, error code or error message was ever returned to quote: the authoritative responder simply did not answer the EDNS0-client-subnet query.
Why: a client that builds an IP-based record set observes none of it against the emulator — not the location mapping, not the NOERROR+SOA NODATA that tells a resolver the name exists but has no data for this client, and not the documented '*' fallback used to serve clients outside every mapped block. Code written against real Route 53 that relies on a NOERROR+SOA NODATA (rather than NXDOMAIN or silence) to stop a resolver retrying will hang or mis-cache, exactly as this check does.
Fix: the authoritative DNS answer-synthesis path for ResourceRecordSets carrying a CidrRoutingConfig — EDNS0 client-subnet option parsing, location lookup against the CIDR collection's blocks (a location matches when its block CONTAINS the client subnet), the LocationName '*' default fallback, and the NOERROR+AA+empty-answer+apex-SOA NODATA built when no location and no default match. Also whatever in that path, or in the control-plane setup it depends on (CreateCidrCollection/ChangeCidrCollection, the ChangeResourceRecordSets batch reaching INSYNC, or the name servers the new zone advertises becoming answerable), never settles inside the check budget: the first graded query never returns, so the request is either never answered or answered by a responder that does not know these record sets.
Traces: route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 242/352 passed (68.8%), 80 mismatched, 30 errored, 0 skipped, 0 unloadable, bootstrap_signal=false. Service route53: 203/256 (79%), 53 failing checks, of which 52 are marked OWNED/ALREADY FILED and this 1 is net-new on this run.

Check route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists, verdict [mismatch], detail: "Error: Check timed out after 60.0s". No HTTP response and no DNS reply were recorded.

What the check does: CreateCidrCollection, then ChangeCidrCollection PUT one location ('lab') holding a single /24 documentation block; CreateHostedZone for a public apex; ChangeResourceRecordSets CREATE one A record set at edge.<apex> with CidrRoutingConfig {CollectionId: <collection>, LocationName: 'lab'} plus a SetIdentifier, waiting for GetChange to report INSYNC; then it forwards DNS A queries with recursion off and an EDNS0 client-subnet option (prefix 24) to name servers from the zone's DelegationSet through a Lambda relay.

Expected, in order: (a) the in-location client subnet is answered with the lab record set's data (NOERROR, AA); (b) the outside client subnet yields (rcode, aa, answers) == (0, True, []) with authority record types == [6], i.e. the zone apex SOA; (c) after a second A record set with LocationName '*' is created at the same name, the outside subnet is answered with the default record's data; (d) the in-location subnet still gets the lab record.

Observed: the run is killed at 60 s inside the (a) poll loop (whose own budget is 120 s), i.e. the emulator had produced no answer yet; steps (b), (c) and (d) were never reached. The check is tagged plane:data / dp:endpoint: it grades the DNS answers themselves and the emulator is the party that must serve them. This is not a missing runner tool, not a TLS or name-resolution failure of the runner, and not an assertion on an account-specific or per-run value — nothing at all came back from the emulator's authoritative responder.

Ownership state: the suite report did NOT mark this check OWNED on this run. The open issue 20261218T065153Z-route53-2-net-new-causes-the-ip-based.md records replay keys for it (`_wait_for#15|Timeout|time.sleep(pause)`) and 20261216T221208Z-route53-5-net-new-causes-tlsa-geoproximity-cidr.md records another (`ask#15|Timeout|return _decode(reply)`); neither binds the current failure site, so the check is ungated by both.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and read the failures under '### route53'.
3. CreateCidrCollection with a unique Name and CallerReference, then ChangeCidrCollection with Changes=[{LocationName: 'lab', Action: 'PUT', CidrList: ['<a /24 block>']}].
4. CreateHostedZone for a public apex (PrivateZone false) and note DelegationSet.NameServers.
5. ChangeResourceRecordSets CREATE one A record set at edge.<apex> with TTL 60, a SetIdentifier, CidrRoutingConfig {CollectionId: <collection id>, LocationName: 'lab'} and one ResourceRecord value; poll GetChange until Status is INSYNC.
6. Send a DNS A query for edge.<apex> with recursion off and an EDNS0 client-subnet option for a /24 INSIDE the lab block to one of the zone's advertised name servers: it must be answered with the lab record set's data (RCODE 0, AA set), well inside the 60 s check budget.
7. Send the same query with a client subnet that lies in NO location: it must come back RCODE 0 (NOERROR), AA set, zero answer records, with the zone apex SOA (type 6) as the authority record.
8. ChangeResourceRecordSets CREATE a second A record set at the same name and type with CidrRoutingConfig LocationName '*' and a different value; wait for INSYNC, then re-send the outside query: it must now be answered with the default record's data, while the inside query still returns the lab record.
9. Confirm the authoritative responder answers EDNS0-client-subnet queries for CidrRoutingConfig record sets at all, instead of leaving the query unanswered until the check budget expires.
