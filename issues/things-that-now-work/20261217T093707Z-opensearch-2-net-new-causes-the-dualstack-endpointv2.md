Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4 opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata opensearch.application-update-app-config-value-over-limit-rejected
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4|run#12|AssertionError|assert mismatch is None, f"the version 2 endpoint {host!r} is wrong: {mismatch}"
Issue-Key: opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata|run#11|AssertionError|assert mismatch is None, f"the version 2 endpoint {v2_name!r} is wrong: {mismatch}"
Issue-Key: opensearch.application-update-app-config-value-over-limit-rejected|run#13|AssertionError|assert (code, folded) == (
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# opensearch: 2 net-new causes — the dualstack EndpointV2 is published on an '*.aos.<region>.on.aws' host the emulator does not serve, and UpdateApplication's appConfigs length refusal truncates the echoed value

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
TWO net-new root causes on service `opensearch`, each grounded in failing behavioral checks the suite report marked neither ALREADY FILED nor OWNED. This bundle must close TWO causes before submitting; each cause below names its own failing check ids, and `trace_ids` lists all three checks a fixer must re-replay.

Open issues that do NOT cover either cause (named only so they are not re-filed): 20261211T174125Z-opensearch-route53-domainstatus-endpoint-is-published-as-a.md (it is filed under service `opensearch__route53` and carries that check's replay key; it is about the v1 DomainStatus.Endpoint being a host:port authority with a path prefix — Cause 1 here is about the SECOND, dualstack endpoint being published as an AWS-form DNS host the emulator serves nothing on, a different member and different checks), 20261212T110111Z-ec2-elbv2-opensearch-the-internal-scheme-alb-in.md (an ELBv2 DNSName), and 20261209T121148Z-opensearch-constraint-refusal-message-text-diverges-from-aws.md (four other validation paths; it carries none of these replay keys). Neither cause is a refusal of an operation a fixed issue claimed to fix, so nothing here is a reopening.

=== Cause 1 of 2: the version-2 (dualstack) domain endpoint is published on a host the emulator does not serve, so no client can reach it ===
Failing checks: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4, opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata.
AWS: Smithy: DomainStatus.EndpointV2 (ServiceUrl) is documented as "If IPAddressType is set to dualstack, a version 2 domain endpoint is provisioned. This endpoint functions like a normal endpoint, except that it works with both IPv4 and IPv6 IP addresses", and Endpoints documents the dualstack form 'vpcv2':'vpc-endpoint-….aos.<region>.on.aws'. The requirement a client depends on is that the published address is an address that actually answers index/search requests: on AWS the host resolves (A records for an IPv4 endpoint, AAAA for the dualstack one) and serves the domain's REST API.
Emulator: the second endpoint is published as `https://search-<domain>-<suffix>.aos.<region>.on.aws` — an AWS-form hostname that is not one of the emulator's own hosts and that nothing in the emulator answers on. The replay reports it verbatim: "the emulator published https://search-…-….aos.us-west-2.on.aws: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The emulator has therefore announced an address other than the one it is reached on.
Why: a client that reads EndpointV2 (the documented way to talk to a dualstack domain, and what every IPv6-capable SDK/agent uses) cannot connect at all — every request to the published host fails at name resolution or connect, and the dualstack/IPv4 endpoint behavior behind it (AAAA answers for a dualstack domain, NODATA for an IPv4-only one, and the refusal to revert IPAddressType to ipv4) is unreachable.
Fix: the DomainStatus projection that publishes EndpointV2 / Endpoints["vpcv2"] — it must publish an address the emulator actually serves the domain data plane on (the same listener the v1 endpoint resolves to), not a synthesised aos.<region>.on.aws host.
Traces: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4, opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata.

=== Cause 2 of 2: the UpdateApplication appConfigs length ValidationException truncates the value it echoes instead of quoting it in full ===
Failing check: opensearch.application-update-app-config-value-over-limit-rejected.
AWS: Smithy: UpdateApplication (PUT /2021-01-01/opensearch/application/{id}) takes appConfigs (AppConfigs, length 0..200) of AppConfig whose `value` targets AppConfigValue with @length min 1 max 4096; ValidationException (400) is modeled. Recorded behavior: a value one character over the bound is refused with ValidationException whose message is the standard constraint sentence — fixed text `1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>`, where the value is the submitted string echoed in full, the member path is the offending member (`appConfigs.<1-based index>.member.value`) and the max is the modeled bound (4096). The stored value is untouched and a value of exactly 4096 characters is then accepted.
Emulator: the error code (ValidationException), the member path (`appConfigs.1.member.value`) and the constraint clause are all correct, but the echoed value is cut off and replaced with a byte-count marker: the message reads `1 validation error detected: Value 'uuuu…uuu... [4097 bytes]' at 'appConfigs.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 4096`. The `... [<n> bytes]` suffix is emulator-authored text that AWS never emits.
Why: the message is a requirement of the error class; a client (or a test, or a support workflow) that parses the refusal to recover the rejected value, or that compares AWS's message, sees text AWS never sends. Because the check is cut at this assertion, the legs behind it — that the refused update leaves the stored value untouched and that an exactly-4096-character value is accepted — are also left unverified.
Fix: the request-validation layer that formats constraint refusals for this service (the length-constraint message builder) — echo the submitted value in full rather than eliding it with a byte count.
Traces: opensearch.application-update-app-config-value-over-limit-rejected.

## Evidence
Cause 1 — opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4 (mismatch):
  AssertionError: the version 2 endpoint 'search-sim2real-osd-aa94d587e3a4-fii4kv7uovx4.aos.us-west-2.on.aws' is wrong: the emulator published https://search-sim2real-osd-aa94d587e3a4-fii4kv7uovx4.aos.us-west-2.on.aws: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42357/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
Cause 1 — opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata (mismatch):
  AssertionError: the version 2 endpoint 'search-sim2real-osdns-77272ddc2f2a-h5w449xz0vlb.aos.us-west-2.on.aws' is wrong: the emulator published https://search-sim2real-osdns-77272ddc2f2a-h5w449xz0vlb.aos.us-west-2.on.aws: its host is not one of the emulator's own hosts; …
  Expected (AWS): the published version-2 endpoint resolves and serves the domain's REST API (AAAA addresses for a dualstack domain; an IPv4 endpoint answers A records and NODATA for AAAA). Actual: the host is served by nothing in the emulator; the generated name itself (search-<domain>-<id>) and the port are per-run values and not the point — the defect is that the announced host is not an address the emulator is reached on.

Cause 2 — opensearch.application-update-app-config-value-over-limit-rejected (mismatch):
  Expected (AWS, recorded): code "ValidationException", message "1 validation error detected: Value '<the 4097-character submitted value, echoed in full>' at 'appConfigs.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 4096" (fixed text; the value comes from the request, the index/member path from the offending member, 4096 from AppConfigValue's @length).
  Actual (emulator): the same code and member path, but the value is elided —
    AssertionError: a 4097-char appConfigs value was answered with ('ValidationException', "1 validation error detected: Value 'uuuuuuuu…uuuu... [4097 bytes]' at 'appConfigs.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 4096")
  The divergence is the `... [<n> bytes]` truncation marker in place of the remainder of the echoed value.

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. Cause 1: CreateDomain with IPAddressType=dualstack (and separately a public IPv4 domain), wait for DescribeDomain to report the domain, and read DomainStatus.EndpointV2 (and Endpoints). Observe a 'search-<domain>-<suffix>.aos.<region>.on.aws' URL that resolves to / is served by nothing the emulator listens on, so no request to it can succeed. Replay: opensearch.dual-stack-domain-endpoint-answers-aaaa-with-ipv6-and-ip-address-type-cannot-revert-to-ipv4, opensearch.public-domain-ipv4-endpoint-resolves-to-global-addresses-and-aaaa-rejected-with-nodata.
3. Cause 2: CreateApplication(name=<name>, appConfigs=[{key:'opensearchDashboards.dashboardAdmin.users', value:'arn:aws:iam::<account>:user/<name>'}]); wait for ACTIVE; then UpdateApplication(id=<id>, appConfigs=[{key:'opensearchDashboards.dashboardAdmin.users', value:'u'*4097}]). Observe the ValidationException message elides the submitted value as "…... [4097 bytes]" instead of echoing it in full. Replay: opensearch.application-update-app-config-value-over-limit-rejected.
