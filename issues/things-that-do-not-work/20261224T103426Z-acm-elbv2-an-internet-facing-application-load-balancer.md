Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname
Issue-Key: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected|_wait_for#9|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
Issue-Key: acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname|_wait_for#9|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 7931ecfa72bb42c6f4285474f6e71af72c7814d4

# acm__elbv2: an internet-facing application load balancer never leaves State.Code 'provisioning', so neither SNI data-plane scenario can start

> _Note: this issue was identified against the code base at commit `7931ecfa72bb42c6f4285474f6e71af72c7814d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancers

## Description
REOPENS 20261216T212303Z-acm-elbv2-alpnpolicy-is-not-validated-on-createlistener.md (its Cause 3 of 3, "a load balancer never becomes active", filed against the same two check ids): that issue is marked fixed, but an `application`-type, internet-facing load balancer still never leaves `provisioning`. The call is not refused — DescribeLoadBalancers answers HTTP 200 — the state simply never advances, so the fix did not close this cause for ALBs.

Cause 1 of 1: CreateLoadBalancer mints a load balancer whose State.Code stays 'provisioning' forever.

AWS: Smithy (com.amazonaws.elasticloadbalancingv2) models LoadBalancerState.Code as LoadBalancerStateEnum with values active | provisioning | active_impaired | failed, and documents it: "The initial state of the load balancer is provisioning. After the load balancer is fully set up and ready to route traffic, its state is active." Recorded behavior: DescribeLoadBalancers on a freshly created internet-facing application load balancer (two subnets, one security group) reports State.Code 'provisioning' and then, within the provisioning window, 'active' — this is exactly what the `load_balancer_available` waiter polls for and the precondition for creating a listener and exercising any data-plane (TLS/SNI) behaviour on it.

Emulator: State.Code is reported as 'provisioning' on every DescribeLoadBalancers for the whole wait and never becomes 'active'. Both checks abort in their shared `_https_load_balancer` helper with `AssertionError: timed out waiting for the load balancer to become active; last observed {'Code': 'provisioning'}`, before CreateListener is ever called, so none of the SNI assertions (ECDSA/RSA match selection, default-certificate fallback for an unmatched SNI name, handshake failure when SNI matches only a certificate the client cannot use) is reached.

Why: a client that waits for readiness the documented way — the SDK's load-balancer-available waiter, or any poll of State.Code == 'active' — blocks forever, so every application load balancer the emulator mints is unusable to any caller that gates listener creation or traffic on readiness. Code that branches on the enum sees a state the resource never leaves, and no failure/alternate terminal state ('failed', 'active_impaired') is reported either.

Fix: the load-balancer state transition in the elbv2 crate's state — provisioning -> active must be reached for Type='application' (Scheme='internet-facing') load balancers as well, not just for the type the earlier fix covered; DescribeLoadBalancers must then report State.Code 'active' (Reason stays absent for a healthy balancer).

Traces: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected, acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname.

## Evidence
Both failing checks stop at the same place in their helper:

  File "check_acm__elbv2_sni_*.py", line 159, in _https_load_balancer
    _wait_for(
  File "check_acm__elbv2_sni_*.py", line 69, in _wait_for
    raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
  AssertionError: timed out waiting for the load balancer to become active; last observed {'Code': 'provisioning'}

Expected (AWS, and the Smithy doc on LoadBalancerState.Code): DescribeLoadBalancers(LoadBalancerArns=[<arn>])['LoadBalancers'][0]['State'] == {'Code': 'active'} within the provisioning window.
Actual (emulator): {'Code': 'provisioning'} on every poll until the wait deadline; the balancer never reaches any terminal state.

The ARNs, DNS names and the number of polls differ per run and are not part of the requirement; the requirement is that the state advances from 'provisioning' to 'active'.

## Steps to Reproduce
1. CreateSecurityGroup in the default VPC and authorize TCP 443 ingress.
2. elbv2 CreateLoadBalancer(Name=<unique>, Subnets=[<two subnet ids>], SecurityGroups=[<sg>], Scheme='internet-facing', Type='application').
3. Poll elbv2 DescribeLoadBalancers(LoadBalancerArns=[<arn from step 2>]) and read LoadBalancers[0].State.
   Observed: State == {'Code': 'provisioning'} on every poll, indefinitely.
   Expected: State.Code becomes 'active' (the SDK waiter 'load_balancer_available' returns).
4. Because step 3 never completes, CreateListener(Protocol='HTTPS', Port=443, SslPolicy='ELBSecurityPolicy-TLS13-1-2-2021-06', Certificates=[{CertificateArn: <imported ACM arn>}]) and the subsequent SNI handshakes are never attempted.
