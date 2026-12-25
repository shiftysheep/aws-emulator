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
Issue-Commit: 8837eaddb071a81a5c0be7eceb110616f814512a

# elbv2 DescribeSSLPolicies catalog omits the 2026-07 CNSA 2.0 post-quantum predefined policies

> _Note: this issue was identified against the code base at commit `8837eaddb071a81a5c0be7eceb110616f814512a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSSLPolicies

## Description
1 cause: the emulator's predefined SSL-policy catalog is missing entries AWS serves.

Cause 1 of 1: DescribeSSLPolicies does not return the CNSA2 / FIPS / post-quantum TLS 1.3 policies.
AWS: Smithy DescribeSSLPolicies (Names optional, LoadBalancerType optional, paginated by Marker/PageSize) returns SslPolicies as a list of SslPolicy{Name, SslProtocols, Ciphers[{Name, Priority}], SupportedLoadBalancerTypes}; a call that names no Names enumerates the whole predefined catalog for the load-balancer type. Recorded behavior shows that catalog includes ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07 (SslProtocols TLSv1.2 and TLSv1.3; Ciphers TLS_AES_256_GCM_SHA384 priority 1, ECDHE-ECDSA-AES256-GCM-SHA384 priority 2, ECDHE-RSA-AES256-GCM-SHA384 priority 3; SupportedLoadBalancerTypes application) and ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07 (SslProtocols TLSv1.3; Ciphers TLS_AES_256_GCM_SHA384 priority 1; SupportedLoadBalancerTypes application).
Emulator: answers 200 and every other catalog entry matches, but both policy names are absent from $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member.
Why: a client that enumerates the catalog to pick a security policy cannot discover the post-quantum/CNSA 2.0 options at all, so policy-selection logic that filters on them finds nothing and any configuration flow pinned to those names (CreateListener / ModifyListener with that SslPolicy, or a compliance check asserting the policy is offered) is unreachable against the emulator even though AWS offers it.
Fix: the static predefined SSL-policy catalog (seed/state data) that DescribeSSLPolicies reads in the elasticloadbalancingv2 service crate - add the two policies with their protocols, ordered ciphers and supported load-balancer types.
Traces: elbv2-catalog-describe-ssl-policies#task#1.

## Evidence
elbv2-catalog-describe-ssl-policies#task#1 DescribeSSLPolicies, expected 200 / actual 200, diverging on two array members of $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member:
- member[Name="ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07"]: expected {'SslProtocols': {'member': ['TLSv1.2', 'TLSv1.3']}, 'Name': 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07', 'Ciphers': {'member': [{'Name': 'TLS_AES_256_GCM_SHA384', 'Priority': '1'}, {'Name': 'ECDHE-ECDSA-AES256-GCM-SHA384', 'Priority': '2'}, {'Name': 'ECDHE-RSA-AES256-GCM-SHA384', 'Priority': '3'}]}, 'SupportedLoadBalancerTypes': {'member': 'application'}}; got None (missing).
- member[Name="ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07"]: expected {'SslProtocols': {'member': 'TLSv1.3'}, 'Name': 'ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07', 'Ciphers': {'member': {'Name': 'TLS_AES_256_GCM_SHA384', 'Priority': '1'}}, 'SupportedLoadBalancerTypes': {'member': 'application'}}; got None (missing).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Call DescribeSSLPolicies with no Names filter (POST 'Action=DescribeSSLPolicies&Version=2015-12-01', optionally '&LoadBalancerType=application') against the ELBv2 endpoint.
3. Search the returned SslPolicies list for 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07' and 'ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07': both are absent.
4. Re-replay elbv2-catalog-describe-ssl-policies#task#1.
