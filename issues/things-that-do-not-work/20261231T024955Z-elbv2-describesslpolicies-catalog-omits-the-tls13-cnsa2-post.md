Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-catalog-describe-ssl-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-catalog-describe-ssl-policies
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2|DescribeSSLPolicies|2xx->2xx|$.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[Name="ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07"]
Issue-Key: elbv2|DescribeSSLPolicies|2xx->2xx|$.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[Name="ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07"]
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 88b00d76dbd6cff8fa20d969a0cd6fff5448e959

# elbv2 DescribeSSLPolicies catalog omits the TLS13 CNSA2 post-quantum security policies

> _Note: this issue was identified against the code base at commit `88b00d76dbd6cff8fa20d969a0cd6fff5448e959`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSSLPolicies

## Description
1 cause.

Cause 1 of 1: an unfiltered DescribeSSLPolicies does not return the full predefined security-policy catalog — the TLS13 CNSA2 post-quantum policies are absent from the emulator's catalog.

AWS: Smithy DescribeSSLPolicies -> DescribeSSLPoliciesOutput{SslPolicies: SslPolicies, NextMarker} with input {Names: SslPolicyNames, Marker, PageSize @range 1..400, LoadBalancerType: LoadBalancerTypeEnum} and exactly one modeled error, SSLPolicyNotFoundException / awsQueryError 'SSLPolicyNotFound' / 400. The model does not enumerate the policy names, so the catalog's membership is recorded behavior only: the recording shows a 200 response whose SslPolicies.member list includes, in addition to the policies the emulator does serve, 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07' (SslProtocols member = [TLSv1.2, TLSv1.3]; Ciphers member = TLS_AES_256_GCM_SHA384 Priority 1, ECDHE-ECDSA-AES256-GCM-SHA384 Priority 2, ECDHE-RSA-AES256-GCM-SHA384 Priority 3; SupportedLoadBalancerTypes member = application) and 'ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07' (SslProtocols member = TLSv1.3; Ciphers member = TLS_AES_256_GCM_SHA384 Priority 1; SupportedLoadBalancerTypes member = application). A predefined policy is a fixed, service-published catalog entry, not a per-account or per-run value, so each entry's name, SslProtocols, Ciphers (name + priority ordering) and SupportedLoadBalancerTypes are requirements.

Emulator: HTTP 200 with a well-formed DescribeSSLPoliciesResponse, but $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member contains no entry with Name 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07' and no entry with Name 'ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07' (both resolve to None). No error is raised; the response simply under-reports the catalog.

Why: a client enumerating predefined policies to choose a listener's SslPolicy cannot discover the CNSA2/post-quantum FIPS policies at all, so policy-selection logic that filters the catalog for a TLS1.3 or post-quantum capable policy finds nothing and either falls back to a weaker policy or fails. Any subsequent CreateListener/ModifyListener that names one of these policies is also unreachable through a discover-then-select flow, and conformance tooling that diffs the served catalog against AWS's published list reports a false gap in the account rather than in the emulator.

Fix: the DescribeSSLPolicies handler's predefined security-policy catalog (the seeded policy table in the ELBv2 service crate's state, from which the operation filters by Names/LoadBalancerType and paginates by Marker/PageSize) — the two entries are missing from that table, so the handler, its filtering and its serializer are otherwise correct and only the catalog data needs extending, with each entry carrying its SslProtocols, its priority-ordered Ciphers and SupportedLoadBalancerTypes = application.

Traces: elbv2-catalog-describe-ssl-policies#task#1 (DescribeSSLPolicies, unfiltered catalog listing; cluster of 1).

## Evidence
Replay of fixture elbv2-catalog-describe-ssl-policies, step task#1, operation DescribeSSLPolicies, service elbv2.

Expected status 200, actual status 200 — the divergence is in the response body, verdict 'mismatch':
- $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[Name="ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07"]: missing. Expected {'SslProtocols': {'member': ['TLSv1.2', 'TLSv1.3']}, 'Name': 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07', 'Ciphers': {'member': [{'Name': 'TLS_AES_256_GCM_SHA384', 'Priority': '1'}, {'Name': 'ECDHE-ECDSA-AES256-GCM-SHA384', 'Priority': '2'}, {'Name': 'ECDHE-RSA-AES256-GCM-SHA384', 'Priority': '3'}]}, 'SupportedLoadBalancerTypes': {'member': 'application'}}; got None.
- $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[Name="ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07"]: missing. Expected {'SslProtocols': {'member': 'TLSv1.3'}, 'Name': 'ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07', 'Ciphers': {'member': {'Name': 'TLS_AES_256_GCM_SHA384', 'Priority': '1'}}, 'SupportedLoadBalancerTypes': {'member': 'application'}}; got None.

No status, error code or error message diverges here: the status is 200 on both sides and no modeled error (SSLPolicyNotFound) is involved. The divergence is purely the two absent catalog members. Divergence key: service=elbv2|DescribeSSLPolicies|status=200->200|keys=$.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[Name="ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07"],$.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[Name="ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07"].

Model consulted: Smithy DescribeSSLPolicies (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model) — input {Names, Marker, PageSize @range 1..400, LoadBalancerType}, output {SslPolicies, NextMarker}, error SSLPolicyNotFoundException / awsQueryError 'SSLPolicyNotFound' / 400. The model carries no enumeration of predefined policy names, hence 'recorded behavior only' for catalog membership.

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm /__admin/health answers 200.
2. Signing for the ELBv2 service, POST an AWS Query request to the ELBv2 endpoint with 'Action=DescribeSSLPolicies&Version=2015-12-01' and no Names/LoadBalancerType filter, so the full predefined catalog is returned.
3. Read $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member and look up the entries whose Name is 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07' and 'ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07'. Both are absent; AWS returns both, each with its SslProtocols, its priority-ordered Ciphers and SupportedLoadBalancerTypes = application.
4. Optionally POST 'Action=DescribeSSLPolicies&Version=2015-12-01&Names.member.1=ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07' to confirm the named lookup cannot find it either.
5. Re-replay fixture elbv2-catalog-describe-ssl-policies step task#1 to confirm the fix.
