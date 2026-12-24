Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata|run#23|AssertionError|assert len(soa) == 1, f"the NODATA reply carries {len(soa)} SOA records: {aaaa_reply!r}"
Issue-Key: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4|_poll#13|Timeout|time.sleep(delay)
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: c42c56441fa9b50315b893e63a83ca07d135db08

# opensearch: 2 net-new domain-endpoint-DNS causes — a NODATA (AAAA on an IPv4 endpoint) reply carries no SOA in its authority section, and a dual-stack domain's endpoint-DNS lifecycle never reaches a verdict

> _Note: this issue was identified against the code base at commit `c42c56441fa9b50315b893e63a83ca07d135db08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Two net-new root causes in the way the emulator publishes and resolves OpenSearch domain endpoints (suite group `domain-endpoint-dns`, service heading `### opensearch`). Both are net-new: no open issue carries either replay key. The nearest open issue, 20261211T174125Z-opensearch-route53-domainstatus-endpoint-is-published-as-a.md, is about the *form* of the published Endpoint value (a host:port authority with a path prefix) and is owned by an `opensearch__route53` check; it does not cover either cause below, which are about the DNS answers served for a published endpoint name and about the dual-stack (EndpointV2) path.

Cause 1 of 2: an AAAA query for an IPv4-only (public) domain endpoint is answered NOERROR with an empty answer section but with an EMPTY authority section — the zone's SOA record is missing, so the reply is not a well-formed NODATA. Failing check id: opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata.
AWS: DomainStatus.Endpoint (Smithy: DomainStatus.Endpoint -> ServiceUrl, "Domain-specific endpoint used to submit index, search, and data upload requests") is published in a zone whose authoritative servers answer per RFC 2308: a name that exists but has no record of the queried type is answered NOERROR (rcode 0) with zero answers AND exactly one SOA record for the enclosing zone in the authority section (a NODATA answer, which is what lets a resolver cache the negative result for the SOA's minimum TTL). The model says nothing about DNS record content, so beyond the endpoint member this is recorded behavior only: the recording shows the AAAA query for the IPv4 endpoint answered rcode 0, answer section empty, authority section carrying one SOA.
Emulator: the same AAAA query is answered rcode 0 with an empty answer section and an empty authority section — zero SOA records. Replayed reply: {'qr': True, 'rcode': 0, 'question': [(<endpoint-name>, 28, 1)], 'answer': [], 'authority': []}. (The question name, id and port in that dump are per-run values, not requirements; the requirement is `len(authority SOA records) == 1`.)
Why: a client or resolver that relies on AWS's behavior cannot distinguish "this name has no AAAA" from "this answer carries no negative-caching information". Stub resolvers and libraries that implement negative caching (and happy-eyeballs/dual-stack clients that probe AAAA before A) get no SOA minimum TTL to cache against, so they re-query on every lookup; resolver implementations that treat a NOERROR/empty/no-SOA reply as malformed or as a lame answer will retry or SERVFAIL instead of falling straight back to the A record, turning a normal IPv4-only endpoint lookup into a stall.
Fix: the emulator's DNS responder — the component that serves A/AAAA/CNAME for published OpenSearch domain endpoint names — must emit the enclosing zone's SOA in the authority section whenever it answers NOERROR with no records of the queried type (and, by the same rule, on NXDOMAIN). This is the responder's negative-answer path, not the opensearch handler.

Cause 2 of 2: the dual-stack domain endpoint-DNS lifecycle never reaches a verdict — the check consumes its entire budget and is cut off at 60s with no response from the sequence CreateDomain(IPAddressType=dualstack) -> DescribeDomain until EndpointV2 is published -> AAAA/A for EndpointV2 -> UpdateDomainConfig(IPAddressType=ipv4) refusal. Failing check id: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4.
AWS: Smithy: IPAddressType is an enum of exactly {ipv4, dualstack}; DomainStatus.EndpointV2 is documented "If IPAddressType to set to dualstack, a version 2 domain endpoint is provisioned. This endpoint functions like a normal endpoint, except that it works with both IPv4 and IPv6 IP addresses", and DomainStatus.DomainEndpointV2HostedZoneId is "The dual stack hosted zone ID for the domain". So a dualstack CreateDomain must settle with DomainStatus.IPAddressType == "dualstack" and a published EndpointV2 within the domain's normal creation time; that name must answer both AAAA (non-IPv4-mapped IPv6 addresses) and A. Recorded behavior only for the revert: UpdateDomainConfig(IPAddressType="ipv4") on a dualstack domain is refused with ValidationException and the message "Domains in dualstack mode are not allowed to change IP Address Type" — fixed text in full, with no variable part — and the refused call leaves DomainStatus.IPAddressType == "dualstack".
Emulator: no verdict is produced at all. The replay reports only `Check timed out after 60.0s`; the sibling check in the same group (Cause 1) created its domain, its relay vantage and resolved A records inside the same budget, so the budget itself is not the obstacle — the dual-stack-specific path blocks. Hypothesis: EndpointV2 is never published for IPAddressType=dualstack, so the DescribeDomain poll for it never terminates; the AAAA-for-EndpointV2 poll and the IPAddressType-revert refusal are therefore never exercised either.
Why: every dual-stack client is dead in the water — it waits forever on DescribeDomain for the EndpointV2 it is documented to receive, never gets an IPv6 address for the domain, and the guard that must refuse a dualstack->ipv4 revert is never reached, so a client can silently believe a revert succeeded.
Fix: the opensearch domain state and the CreateDomain/DescribeDomain/UpdateDomainConfig handlers — publish EndpointV2 (and DomainEndpointV2HostedZoneId) and settle IPAddressType when a domain is created dualstack, have the DNS responder serve AAAA (real IPv6, not IPv4-mapped) and A for that name, and add the UpdateDomainConfig validation that refuses an IPAddressType change away from dualstack with the ValidationException above while leaving the stored value untouched. Relevant files: services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs and src/ops/ (CreateDomain, DescribeDomain, UpdateDomainConfig).

Traces: opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata (Cause 1); opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4 (Cause 2).

## Evidence
Cause 1 — opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata:
  Expected (AWS): AAAA query for DomainStatus.Endpoint -> rcode 0 (NOERROR), answer section empty, authority section carrying exactly 1 SOA record for the enclosing zone.
  Actual (emulator): rcode 0, answer [], authority [] — 0 SOA records.
  Replay assertion: `assert len(soa) == 1, f"the NODATA reply carries {len(soa)} SOA records: {aaaa_reply!r}"` ->
  AssertionError: the NODATA reply carries 0 SOA records: {'id': 42754, 'qr': True, 'rcode': 0, 'question': [('<endpoint-name>.', 28, 1)], 'answer': [], 'authority': []}
  (The A lookup for the same name and the rcode/empty-AAAA-answer assertions passed; only the SOA in the authority section is missing.)

Cause 2 — opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4:
  Expected (AWS): CreateDomain(IPAddressType='dualstack') settles with DomainStatus.IPAddressType=='dualstack' and a published EndpointV2; that name answers AAAA with non-IPv4-mapped IPv6 addresses and A with IPv4 addresses; UpdateDomainConfig(IPAddressType='ipv4') is refused with ('ValidationException', 'Domains in dualstack mode are not allowed to change IP Address Type') and DescribeDomain still reports IPAddressType=='dualstack'.
  Actual (emulator): no verdict — `Error: Check timed out after 60.0s`. The sequence produced no DescribeDomain read satisfying `bool(st.get('EndpointV2'))` within the budget, and the AAAA/A resolution and the revert-refusal assertions were never reached. A sibling check in the same group created a domain, a relay Lambda and resolved A records within the same 60s budget, so the budget is not the blocker.

## Steps to Reproduce
Cause 1:
1. CreateDomain with EngineVersion OpenSearch_2.19, a public (non-VPC) config and IPAddressType left at the default ipv4; poll DescribeDomain until DomainStatus.Endpoint is published.
2. From a vantage that can reach the emulator's resolver, send a DNS query of type AAAA (28) for the published Endpoint name.
3. Observe the reply: rcode is 0 and the answer section is correctly empty, but the authority section carries no SOA record. AWS returns exactly one SOA for the enclosing zone.

Cause 2:
1. CreateDomain with EngineVersion OpenSearch_2.19, IPAddressType='dualstack', ClusterConfig t3.small.search x1, EBS gp3 10 GiB and an AccessPolicies document allowing the account root.
2. Poll DescribeDomain for DomainStatus.EndpointV2 — it is never published, so the poll never terminates and the check is cut off at its budget.
3. (Unreached, and to be verified once step 2 settles) Query AAAA and A for EndpointV2 and expect non-IPv4-mapped IPv6 and IPv4 answers respectively; then call UpdateDomainConfig(DomainName=<domain>, IPAddressType='ipv4') and expect ValidationException 'Domains in dualstack mode are not allowed to change IP Address Type' with DescribeDomain still reporting IPAddressType='dualstack'.
