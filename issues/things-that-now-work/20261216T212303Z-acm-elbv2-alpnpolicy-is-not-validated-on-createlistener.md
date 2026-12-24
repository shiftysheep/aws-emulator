Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__elbv2.tls-listener-two-alpn-policy-names-rejected acm__elbv2.modify-listener-two-alpn-policy-names-rejected acm__elbv2.tls-listener-unknown-alpn-policy-name-rejected acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname
Issue-Key: acm__elbv2.tls-listener-two-alpn-policy-names-rejected|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: acm__elbv2.modify-listener-two-alpn-policy-names-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: acm__elbv2.tls-listener-unknown-alpn-policy-name-rejected|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected|_wait_for#9|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
Issue-Key: acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname|_wait_for#9|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__elbv2: AlpnPolicy is not validated on CreateListener/ModifyListener, and a load balancer never leaves provisioning (3 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateListener

## Description
Three independent root causes. All three must be closed before this issue is submitted.

Cause 1 of 3: more than one ALPN policy name is accepted.
AWS: recorded behavior only. A TLS listener takes at most one AlpnPolicy entry; two are refused HTTP 400 ValidationError "Up to '1' ALPN policy can be specified, but '2' were specified" — fixed text "Up to '" ... "' ALPN policy can be specified, but '" ... "' were specified" with the bound (1) and the count sent by the request. The refused CreateListener leaves no listener on the port, and a refused ModifyListener leaves the listener's existing AlpnPolicy unchanged; the same call with one name is accepted.
Emulator: both CreateListener and ModifyListener answer HTTP 200 and store the two-element list (DescribeListeners reports AlpnPolicy ['HTTP1Only', 'HTTP2Only']).
Why: a listener is created with a configuration AWS cannot express, and the refusal that tells the caller the member is single-valued never arrives.
Fix: the AlpnPolicy validation shared by the elbv2 CreateListener and ModifyListener handlers.
Traces: acm__elbv2.tls-listener-two-alpn-policy-names-rejected, acm__elbv2.modify-listener-two-alpn-policy-names-rejected.

Cause 2 of 3: an ALPN policy name outside the published set is accepted.
AWS: recorded behavior only. A name that is not one of the published ALPN policies is refused HTTP 400 ALPNPolicyNotFound "ALPN policy [<name>] is not found" — fixed text "ALPN policy [" ... "] is not found" with the name from the request (the recording used HTTP2Required) — and no listener is created; the same call with a published name (HTTP2Only) is accepted.
Emulator: CreateListener answers HTTP 200 and stores AlpnPolicy ['HTTP2Required'].
Why: a typo in an ALPN policy name is stored instead of refused, and the distinct ALPNPolicyNotFound code a client branches on never appears.
Fix: the AlpnPolicy name lookup in the elbv2 listener handlers.
Traces: acm__elbv2.tls-listener-unknown-alpn-policy-name-rejected.

Cause 3 of 3: a load balancer never becomes active.
AWS: recorded behavior only. DescribeLoadBalancers reports State.Code 'provisioning' and then 'active' within the provisioning window, which is the precondition for any data-plane (SNI/handshake) behaviour on its listeners.
Emulator: State.Code stays 'provisioning' for the whole wait — the checks fail with 'timed out waiting for the load balancer to become active; last observed {"Code": "provisioning"}' — so neither SNI scenario can run.
Why: a client waiting on the documented active state (the SDK waiter does exactly this) never proceeds, so every load balancer the emulator mints is unusable for anything that waits for readiness.
Fix: the load-balancer state transition in the elbv2 crate's state (provisioning -> active).
Traces: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected, acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname.

## Evidence
Cause 1 — 'the call was expected to be refused but succeeded: {Listeners: [{..., AlpnPolicy: [\'HTTP1Only\', \'HTTP2Only\']}], HTTPStatusCode: 200}' (CreateListener) and the same with ['HTTP2Only', 'HTTP1Only'] on ModifyListener; expected ('ValidationError', "Up to '1' ALPN policy can be specified, but '2' were specified").
Cause 2 — 'the call was expected to be refused but succeeded: {Listeners: [{..., AlpnPolicy: [\'HTTP2Required\']}], HTTPStatusCode: 200}'; expected ('ALPNPolicyNotFound', 'ALPN policy [HTTP2Required] is not found').
Cause 3 — 'timed out waiting for the load balancer to become active; last observed {\'Code\': \'provisioning\'}'.

## Steps to Reproduce
1. CreateLoadBalancer (network), CreateTargetGroup, then CreateListener(Protocol=TLS, Port=443, SslPolicy=ELBSecurityPolicy-TLS13-1-2-2021-06, Certificates=[{CertificateArn: <acm arn>}], AlpnPolicy=['HTTP1Only','HTTP2Only']) — observe HTTP 200 (cause 1); repeat the two-name list via ModifyListener on an existing listener.
2. Same CreateListener with AlpnPolicy=['HTTP2Required'] — observe HTTP 200 (cause 2).
3. CreateLoadBalancer and poll DescribeLoadBalancers until State.Code == 'active' — it stays 'provisioning' (cause 3).
