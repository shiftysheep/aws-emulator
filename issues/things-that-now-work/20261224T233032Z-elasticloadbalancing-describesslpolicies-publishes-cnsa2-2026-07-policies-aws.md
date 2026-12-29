Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-account-limits-and-ssl-policy-discovery
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-account-limits-and-ssl-policy-discovery elbv2-load-balancer-listener-rule-lifecycle-error-conditions
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|DescribeSSLPolicies|2xx->2xx|$.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[*]
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 5b88b44b2868d33dbf5f9452f86e0a37b7c1bab8

# elasticloadbalancing DescribeSSLPolicies publishes CNSA2 2026-07 policies AWS does not

> _Note: this issue was identified against the code base at commit `5b88b44b2868d33dbf5f9452f86e0a37b7c1bab8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSSLPolicies

## Description
1 cause.

Cause 1 of 1: the predefined security-policy catalogue DescribeSSLPolicies publishes carries entries AWS does not publish, so an unfiltered discovery read returns a longer SslPolicies list than AWS returns.

AWS: Smithy DescribeSSLPolicies (input Names/Marker/PageSize range 1..400/LoadBalancerType enum application|gateway|network; output SslPolicies + NextMarker; sole error SSLPolicyNotFoundException, awsQueryError SSLPolicyNotFound, HTTP 400) does not enumerate the policy set itself - the published catalogue is recorded behavior only. The recording for this read answers HTTP 200 with a SslPolicies list whose last member is at index 45, i.e. exactly 46 predefined policies for the request made; there is no member at index 46. Every member AWS returns carries Name, SslProtocols, Ciphers (Name + 1-based Priority) and SupportedLoadBalancerTypes.

Emulator: HTTP 200 (status matches) but the list is longer. At $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[46] AWS has no member and the emulator emits one more policy - in this replay the 'CNSA2' family entry with SslProtocols [TLSv1.2, TLSv1.3], SupportedLoadBalancerTypes [application] and three AES-256-GCM ciphers. The emulator's catalogue ends with a two-entry CNSA2/2026-07 family (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/ops/describe_ssl_policies.rs lines 1121-1136, POLICY_CATALOGUE) that the recorded AWS catalogue does not contain; the names and cipher lists are examples of the surplus, the requirement is that the published set match AWS's, member for member and in AWS's order.

Why: DescribeSSLPolicies is the discovery read clients use to choose a security policy before CreateListener/ModifyListener. A catalogue carrying policies AWS does not publish makes the emulator accept and report a listener SslPolicy that real ELBv2 refuses with SSLPolicyNotFound, so a configuration validated against the emulator fails on AWS. It also breaks any client that counts or indexes the catalogue, or that pages it with PageSize/Marker, because the page boundaries and NextMarker fall in different places than on AWS. The same surplus leaks into every reader of the catalogue in this crate (publishes_policy, policy_ssl_protocols, policy_ciphers), so the listener-side acceptance of a policy name diverges with it.

Fix: the operation's state/data - the POLICY_CATALOGUE constant backing DescribeSSLPolicies (and, through publishes_policy, the listener writes that validate against it). The handler's selection, filtering and pagination logic is not implicated; only the set of entries it serves is.

Traces: elbv2-account-limits-and-ssl-policy-discovery#task#2 (representative; cluster of 2) and elbv2-load-balancer-listener-rule-lifecycle-error-conditions#task#2.

## Evidence
Replay verdict 'mismatch', expected_status 200, actual_status 200, divergence key service=elasticloadbalancing|DescribeSSLPolicies|status=200->200|keys=$.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[46].

Detail: $.DescribeSSLPoliciesResponse.DescribeSSLPoliciesResult.SslPolicies.member[46]: value_mismatch (expected None, got {'SslProtocols': {'member': ['TLSv1.2', 'TLSv1.3']}, 'Ciphers': {'member': [{'Name': 'TLS_AES_256_GCM_SHA384', 'Priority': '1'}, {'Name': 'ECDHE-ECDSA-AES256-GCM-SHA384', 'Priority': '2'}, {'Name': 'ECDHE-RSA-AES256-GCM-SHA384', 'Priority': '3'}]}, 'Name': 'ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07', 'SupportedLoadBalancerTypes': {'member': 'application'}}).

Expected: the SslPolicies list ends at member[45] - 46 predefined policies, none of them a 2026-07 CNSA2 policy.
Actual: a 47th member is present, naming a policy the recorded AWS catalogue does not publish.

No status, error code or error message diverges here; the divergence is the body's membership. Source of the surplus in the checkout: services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/ops/describe_ssl_policies.rs:1121-1136.

Not covered by any open issue: the open elasticloadbalancing issues 20261023T060746Z-elasticloadbalancing-elbv2-trust-store-revocation-ca-bundle-target.md, 20261210T211237Z-elasticloadbalancing-describeloadbalancers-dnsname-is-a-host-port-pair.md and 20261223T022411Z-elasticloadbalancing-5-net-new-causes-additionalattributes-refusals-and.md name neither DescribeSSLPolicies nor these fixture steps, and the replay reports this cluster with an empty owned_by.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Signing for service 'elasticloadbalancing' (ELBv2 route key), POST 'Action=DescribeSSLPolicies&Version=2015-12-01' with no Names and no PageSize, exactly as fixture elbv2-account-limits-and-ssl-policy-discovery step task#2 does.
3. Count the SslPolicies.member entries in the 200 response. The emulator returns one more than the recording, with a member present at index 46; AWS's list ends at index 45.
4. Compare the member names against the recorded catalogue: the emulator additionally publishes the 2026-07 CNSA2 family (SupportedLoadBalancerTypes=application).
5. Re-replay elbv2-account-limits-and-ssl-policy-discovery#task#2 and elbv2-load-balancer-listener-rule-lifecycle-error-conditions#task#2 to confirm the fix.
