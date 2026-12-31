Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy elbv2.nlb-target-reports-administrative-override-only-while-in-service elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer elbv2.ip-target-health-reason-tracks-backend-answer elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer elbv2.target-health-reason-and-description-present-unless-healthy elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy|run#15|AssertionError|raise AssertionError(f"the target never failed its health checks: {reads[-3:]!r}")
Issue-Key: elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy|_until#31|AssertionError|raise AssertionError(f"{what} not seen within {budget_s:.0f}s; last read {value!r}")
Issue-Key: elbv2.nlb-target-reports-administrative-override-only-while-in-service|_until#16|AssertionError|raise AssertionError(f"{what} did not happen; the last reads were {seen[-3:]!r}")
Issue-Key: elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer|_until#41|AssertionError|raise AssertionError(f"{what} not reached within {cap:.0f}s; last read {value!r}")
Issue-Key: elbv2.ip-target-health-reason-tracks-backend-answer|_until#41|AssertionError|raise AssertionError(f"{what} not reached within {cap:.0f}s; last read {value!r}")
Issue-Key: elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer|_poll#32|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {value!r}")
Issue-Key: elbv2.target-health-reason-and-description-present-unless-healthy|_wait_state#37|AssertionError|raise AssertionError(f"target never reached {want!r}; last rows {rows!r}")
Issue-Key: elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones|run#33|AssertionError|assert attached[_OFF_ZONE]["TargetHealth"] == {
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 000fdd7e5ec51f486183205ec50a306cea470bf8

# elbv2: 3 net-new causes — DescribeTargetHealth never converges: targets stay 'initial' forever, or report 'healthy' forever regardless of the backend's answer, and a target outside the load balancer's enabled zones reads unhealthy/Target.Timeout instead of unused/Target.NotInUse

> _Note: this issue was identified against the code base at commit `000fdd7e5ec51f486183205ec50a306cea470bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Three net-new root causes in the elbv2 target-health state machine. All three are observed through DescribeTargetHealth on target groups the checks create, register and wire themselves; every call in these checks is an elbv2/ec2 control-plane call, so no runner tool, TLS or name-resolution failure is involved. Nearest open issue 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md describes the same family for the ec2__elbv2 'albos-' checks but carries only those two replay keys and is scoped to ip targets behind an internal ALB; the report leaves all eight checks below unowned, and causes 2 and 3 here are different behaviors (a wrong terminal verdict, not an absent one).

=== Cause 1 of 3: a registered target never leaves 'initial' / Elb.InitialHealthChecking, so no terminal health verdict is ever reached ===
AWS:      Smithy, elasticloadbalancingv2: TargetHealth.State is TargetHealthStateEnum (initial | healthy | unhealthy | unhealthy.draining | unused | draining | unavailable) and TargetHealth.Reason is TargetHealthReasonEnum. The model documents the lifecycle directly on TargetHealth.Reason: 'If the target state is initial, the reason code can be one of ... Elb.RegistrationInProgress - The target is in the process of being registered with the load balancer. Elb.InitialHealthChecking - The load balancer is still sending the target the minimum number of health checks required to determine its health status.' `initial` is therefore a TRANSIENT state: once the load balancer has sent HealthyThresholdCount successful checks the target becomes `healthy` (and then, per the same member doc, 'If the target state is healthy, a reason code is not provided' and 'If the state is healthy, a description is not provided' on TargetHealth.Description), and once it has sent UnhealthyThresholdCount failing checks the target becomes `unhealthy` with Target.ResponseCodeMismatch ('The health checks did not return an expected HTTP code'), Target.Timeout ('The health check requests timed out') or Target.FailedHealthChecks ('The load balancer received an error while establishing a connection to the target or the target response was malformed'). The transition must happen within roughly HealthCheckIntervalSeconds x threshold, not never.
Emulator: the target is pinned at {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'} for every read until the check's budget runs out, for a GENEVE appliance target of a gateway load balancer, for an IP target of an NLB whose backend answers, and for an NLB target with an AdministrativeOverride block. It never advances to `healthy` for a backend that answers nor to `unhealthy` for one that does not — i.e. the health-check evaluator never runs and never counts a threshold.
Why:      a client cannot get a health verdict at all for these target types. Every deployment gate, rollback trigger, autoscaling health source and diagnosis step polls DescribeTargetHealth for `healthy` or `unhealthy`; against this emulator each of those polls hangs until its own timeout and then reports a non-terminal state, which is indistinguishable from a broken deployment.
Fix:      the elbv2 target-health evaluator — the periodic health-check driver for GENEVE/IP/ALB target types and the healthy/unhealthy threshold counters that move a target out of `initial` — plus the DescribeTargetHealth handler that reads it.
Traces:   elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy (reads[-3:] are three identical initial/Elb.InitialHealthChecking rows; 'the target never failed its health checks'); elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy ('the answering ALB address turning healthy not seen; last read {State: initial, Reason: Elb.InitialHealthChecking, Description: Initial health checks in progress}'); elbv2.nlb-target-reports-administrative-override-only-while-in-service ('the target failing its health checks did not happen; the last reads were' three identical initial/Elb.InitialHealthChecking rows for 10.73.9.77:8443).

=== Cause 2 of 3: a target reports 'healthy' permanently and never follows the backend's actual answer, so it never becomes unhealthy when the backend fails or stops answering ===
AWS:      Smithy, elasticloadbalancingv2 TargetHealth.Reason documents the unhealthy reason codes listed above; health state tracks what the target currently answers on HealthCheckPort/HealthCheckPath against Matcher.HttpCode. When a registered backend starts answering a non-matching status (e.g. 503), stops listening, or resets the connection, the target must leave `healthy` and settle `unhealthy` with Target.ResponseCodeMismatch ('Health checks failed with these codes: <the codes actually returned>'), Target.Timeout ('Connection to target timed out') or Target.FailedHealthChecks ('Health checks failed') — the fixed text is the per-reason description above, and for ResponseCodeMismatch the status-code list is taken from what the target actually returned. It must then return to `healthy` (with no Reason and no Description) when the backend answers a matching code again.
Emulator: once a target is reported `healthy` it stays {'State': 'healthy'} for every subsequent read no matter what the backend does. A GENEVE appliance whose health endpoint is made to fail still reads {'State': 'healthy'}; two IP targets (10.72.0.4, 10.72.1.4) whose backends are switched to a failing answer both still read {'State': 'healthy'}; an ALB-type target of an NLB whose ALB stops answering still reads TargetHealth {'State': 'healthy'} with AdministrativeOverride no_override; and an ALB target deliberately given a non-matching answer still reads {'State': 'healthy'}. No read in any of these ever carries an unhealthy State, Reason or Description.
Why:      health is reported as a constant rather than a measurement, so the emulator cannot be used to exercise any failure path: a client never sees an unhealthy target, never sees a Reason/Description pair, and a rollout that broke its backend is reported as fully healthy. Code that branches on Reason (ResponseCodeMismatch vs Timeout vs FailedHealthChecks) never takes a non-healthy branch.
Fix:      the elbv2 health-check evaluator must actually probe the registered target's HealthCheckPort/HealthCheckProtocol/HealthCheckPath and compare the answer to Matcher.HttpCode, re-evaluating on each interval and flipping state in both directions; the DescribeTargetHealth serializer must then emit State plus Reason and Description for every non-healthy state and omit Reason/Description when healthy.
Traces:   elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer ('appliance out of service not reached; last read {State: healthy}'); elbv2.ip-target-health-reason-tracks-backend-answer ('answered targets unhealthy not reached; last read {10.72.0.4: {State: healthy}, 10.72.1.4: {State: healthy}}'); elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer ('the ALB target turning unhealthy did not happen in time; last read ... TargetHealth {State: healthy}'); elbv2.target-health-reason-and-description-present-unless-healthy ("target never reached 'unhealthy'; last rows ... TargetHealth {State: healthy}").

=== Cause 3 of 3: a target in an Availability Zone that is not enabled for its load balancer reads unhealthy/Target.Timeout instead of unused/Target.NotInUse ===
AWS:      Smithy, elasticloadbalancingv2 TargetHealth.Reason: 'If the target state is unused, the reason code can be one of the following values: Target.NotRegistered - The target is not registered with the target group. Target.NotInUse - The target group is not used by any load balancer or the target is in an Availability Zone that is not enabled for its load balancer.' A target whose Availability Zone the load balancer has not enabled is therefore not health-checked at all: it reports State `unused`, Reason `Target.NotInUse`, with the description AWS gives that reason ('Target group is not configured to receive traffic from the load balancer'). The zone-enablement check precedes health checking, so `unhealthy`/`Target.Timeout` is never the answer for such a target.
Emulator: the target registered in the non-enabled zone reads {'State': 'unhealthy', 'Reason': 'Target.Timeout', 'Description': 'Connection to target timed out'} — the emulator health-checks a target it must not health-check and reports a health verdict where AWS reports a wiring verdict.
Why:      `unused`/`Target.NotInUse` is how a client distinguishes 'this target is in a zone the load balancer does not serve / nothing routes here' from 'this target is broken'. Reporting unhealthy/Target.Timeout sends operators and automated remediation after a target backend that is in fact fine, and hides the real misconfiguration (a missing enabled Availability Zone).
Fix:      the elbv2 target-health evaluator's reachability/eligibility input — before health-checking a target, resolve whether its Availability Zone is enabled on the attached load balancer and whether any listener forwards to the group, and short-circuit to unused/Target.NotInUse with that reason's description.
Traces:   elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones ('the target outside the enabled zone reads {State: unhealthy, Reason: Target.Timeout, Description: Connection to target timed out}').

## Evidence
Suite report, ### elbv2 (8 failing checks, none marked ALREADY FILED or OWNED):

Cause 1 — target pinned in 'initial':
  #### [mismatch] elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy
  AssertionError: the target never failed its health checks: [{'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'}, {...same...}, {...same...}]
  #### [mismatch] elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy
  AssertionError: the answering ALB address turning healthy not seen within 5s; last read {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'}
  #### [mismatch] elbv2.nlb-target-reports-administrative-override-only-while-in-service
  AssertionError: the target failing its health checks did not happen; the last reads were [{'Target': {'Id': '10.73.9.77', 'Port': 8443, 'AvailabilityZone': 'us-west-2a'}, 'HealthCheckPort': '8443', 'TargetHealth': {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'}, 'AdministrativeOverride': {'State': 'no_override', 'Reason': 'AdministrativeOverride.NoOverride', 'Description': 'No override is currently active on target'}}, x3]
  Expected: within HealthCheckIntervalSeconds x HealthyThresholdCount / UnhealthyThresholdCount the target leaves 'initial' for 'healthy' (no Reason, no Description) or for 'unhealthy' with one of Target.ResponseCodeMismatch / Target.Timeout / Target.FailedHealthChecks.
  Actual: every read is initial/Elb.InitialHealthChecking until the check's budget ends.

Cause 2 — 'healthy' reported as a constant:
  #### [mismatch] elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer
  AssertionError: appliance out of service not reached within 24s; last read {'State': 'healthy'}
  #### [mismatch] elbv2.ip-target-health-reason-tracks-backend-answer
  AssertionError: answered targets unhealthy not reached within 17s; last read {'10.72.0.4': {'State': 'healthy'}, '10.72.1.4': {'State': 'healthy'}}
  #### [mismatch] elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer
  AssertionError: the ALB target turning unhealthy did not happen in time; last read [{'Target': {'Id': '<alb-arn>', 'Port': 80}, 'HealthCheckPort': '80', 'TargetHealth': {'State': 'healthy'}, 'AdministrativeOverride': {'State': 'no_override', 'Reason': 'AdministrativeOverride.NoOverride', 'Description': 'No override is currently active on target'}}]
  #### [mismatch] elbv2.target-health-reason-and-description-present-unless-healthy
  AssertionError: target never reached 'unhealthy'; last rows [{'Target': {'Id': '<alb-arn>', 'Port': 80}, 'HealthCheckPort': '80', 'TargetHealth': {'State': 'healthy'}, 'AdministrativeOverride': {...no_override...}}]
  Expected: after the backend is made to answer a non-matching code / stop answering, DescribeTargetHealth reports State 'unhealthy' with Reason Target.ResponseCodeMismatch (Description 'Health checks failed with these codes: <codes the target returned>'), Target.Timeout (Description 'Connection to target timed out') or Target.FailedHealthChecks (Description 'Health checks failed'), and returns to 'healthy' with no Reason/Description when the backend answers a matching code again. The ARNs, IP addresses and ports above are this run's values filling the template, not requirements.
  Actual: State stays 'healthy' with no Reason/Description for every read, in both directions.

Cause 3 — zone-ineligible target health-checked anyway:
  #### [mismatch] elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones
  AssertionError: the target outside the enabled zone reads {'State': 'unhealthy', 'Reason': 'Target.Timeout', 'Description': 'Connection to target timed out'}
  Expected: {'State': 'unused', 'Reason': 'Target.NotInUse', 'Description': 'Target group is not configured to receive traffic from the load balancer'} — fixed text, no per-request values.
  Actual: {'State': 'unhealthy', 'Reason': 'Target.Timeout', 'Description': 'Connection to target timed out'}.

## Steps to Reproduce
Boot the emulator from this checkout and use the ec2 + elbv2 clients in us-west-2.

Cause 1:
1. Create a VPC (e.g. 10.76.0.0/16) with a load-balancer subnet and a target subnet, and a security group.
2. CreateTargetGroup with Protocol GENEVE / Port 6081 and TargetType 'ip' (gateway case), or an NLB TCP group with TargetType 'ip', and set HealthCheckIntervalSeconds 5 / HealthyThresholdCount 2 / UnhealthyThresholdCount 2.
3. RegisterTargets with an appliance address in the target subnet; CreateLoadBalancer (Type 'gateway' or 'network') and a listener forwarding to the group; poll DescribeLoadBalancers until State.Code != 'provisioning'.
4. Poll DescribeTargetHealth. Observe the target stays {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking'} indefinitely, whether or not the registered address answers on HealthCheckPort.
5. Repeat with a target group whose targets carry an AdministrativeOverride block — same result.

Cause 2:
1. Same setup, but register addresses that DO answer a matching code on HealthCheckPort, and poll DescribeTargetHealth until State is 'healthy'.
2. Make the backend fail: have it answer 503 (non-matching per Matcher.HttpCode), stop listening, or reset the connection. Wait longer than HealthCheckIntervalSeconds x UnhealthyThresholdCount.
3. Poll DescribeTargetHealth again. Observe State is still 'healthy' with no Reason/Description; it never becomes 'unhealthy' with Target.ResponseCodeMismatch / Target.Timeout / Target.FailedHealthChecks.
4. Repeat with (a) an ALB registered as the target of an NLB TCP group (TargetType 'alb') and (b) a GENEVE appliance group — same result.
5. Restore a matching answer and confirm the state also never moves back, since it never left 'healthy'.

Cause 3:
1. Create a VPC (e.g. 10.77.0.0/16) with subnets in two Availability Zones.
2. CreateLoadBalancer enabling ONLY the first zone's subnet; CreateTargetGroup and a listener forwarding to it.
3. RegisterTargets with one address in the enabled zone and one address in the subnet of the zone the load balancer did NOT enable.
4. Call DescribeTargetHealth. Observe the target in the non-enabled zone reads {'State': 'unhealthy', 'Reason': 'Target.Timeout', 'Description': 'Connection to target timed out'} instead of {'State': 'unused', 'Reason': 'Target.NotInUse', 'Description': 'Target group is not configured to receive traffic from the load balancer'}.
