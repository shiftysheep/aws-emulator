Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected|run#21|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# elbv2: the ALB-target listener-port refusal omits AWS's trailing "or any specified port overrides" clause

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTargets

## Description
Cause 1 of 1: RegisterTargets refuses an `alb`-type target whose target group port no listener of the targeted Application Load Balancer serves — the right class, with the right code — but the refusal sentence is truncated: it stops at "...matches the target group port" and drops AWS's trailing clause "or any specified port overrides". Failing check: elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected.

AWS:      Smithy (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json) models RegisterTargets with required TargetGroupArn and Targets (TargetDescriptions) and the errors InvalidTargetException (awsQueryError InvalidTarget, HTTP 400), TargetGroupNotFoundException, TooManyRegistrationsForTargetIdException and TooManyTargetsException. TargetDescription$Port states the rule: "If the target type is alb, the targeted Application Load Balancer must have at least one listener whose port matches the target group port." The recorded refusal for a registration that breaks that rule is HTTP 400 with error code ValidationError and the message "If the target type is ALB, the target must have at least one listener that matches the target group port or any specified port overrides". That whole sentence is FIXED text for this error class — no ARN, port number, load balancer name or target group name is interpolated into it, so nothing in it comes from the request or from emulator state. The same check also shows the identical RegisterTargets call succeeding once a listener on the group's port is added, so the refusal is about the listener/port rule and nothing else.

Emulator: the same call is refused with the correct code ValidationError but the message "If the target type is ALB, the target must have at least one listener that matches the target group port" — AWS's sentence with its final clause " or any specified port overrides" missing. Everything before that clause matches exactly.

Why:      the message text is part of the API's answer, so any caller that matches the documented refusal text — a test asserting the refusal, an IaC provisioner that branches on the message because the code is the generic ValidationError, or a human reading the failure — sees a sentence AWS never emits. The dropped clause is also the only place the API tells a caller that a per-target Port override can satisfy the rule, so the emulator's wording points the caller at the wrong remedy (change the group port) instead of the one AWS names (register the target with a Port override matching a listener). Hypothesis (not graded by this check, from the code only): crate::state::check_load_balancer_targets is handed the group's port and the bare target ids, not each target's own Port override, so the override path the dropped clause describes may not be honoured at all; only the message is grounded in the failing check.

Fix:      the RegisterTargets handler's `alb`-target validation — the refusal message template behind crate::state::check_load_balancer_targets, which the handler maps to this service's ValidationError. Note the already-FIXED issue 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md: its Cause 4 asked for exactly this validation but quoted the expected sentence without the trailing clause, so the shipped fix reproduced the truncated wording; the class and the code it added are right and only the sentence needs completing. This is a message-text defect, not a missing refusal: the call is correctly refused.

Traces:   failing check elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected (assertion in check_elbv2_register_alb_target_without_a_listener_on_the_group_port_rejected.py line 153). Code citations: services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/ops/register_targets.rs lines 250-266 (the alb branch that calls crate::state::check_load_balancer_targets and maps its refusal to validation_error).

## Evidence
Check elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected creates an internal ALB with a single HTTP listener on port 80, creates two TargetType='alb' target groups (ports 80 and 8080), registers the ALB into the port-80 group (succeeds and reads back through DescribeTargetHealth), then calls RegisterTargets on the port-8080 group with the same ALB ARN.

Expected (AWS):
  Error.Code    = 'ValidationError'
  Error.Message = 'If the target type is ALB, the target must have at least one listener that matches the target group port or any specified port overrides'

Actual (emulator):
  Error.Code    = 'ValidationError'
  Error.Message = 'If the target type is ALB, the target must have at least one listener that matches the target group port'

Replay assertion:
  AssertionError: registering the ALB where no listener uses port 8080 answered ('ValidationError', 'If the target type is ALB, the target must have at least one listener that matches the target group port')

The expected sentence is entirely fixed text for this error class — no generated name, ARN, port or timestamp appears in it — so the divergence is not an artifact of per-run values. The HTTP status (400) and the error code agree; only the trailing clause of the message is missing. The check's later steps (nothing registered after the refusal, then a successful registration once a port-8080 listener exists) were never reached.

## Steps to Reproduce
1. CreateLoadBalancer(Type='application', Scheme='internal', Subnets=[two subnets], SecurityGroups=[sg]) and wait for State.Code='active'.
2. CreateListener(LoadBalancerArn=<ALB>, Protocol='HTTP', Port=80, DefaultActions=[fixed-response 200]).
3. CreateTargetGroup(Protocol='TCP', Port=80, VpcId=<vpc>, TargetType='alb') and CreateTargetGroup(Protocol='TCP', Port=8080, VpcId=<vpc>, TargetType='alb').
4. RegisterTargets(TargetGroupArn=<port-80 group>, Targets=[{'Id': <ALB ARN>}]) — succeeds; DescribeTargetHealth lists the ALB.
5. RegisterTargets(TargetGroupArn=<port-8080 group>, Targets=[{'Id': <ALB ARN>}]). AWS: HTTP 400, code ValidationError, message 'If the target type is ALB, the target must have at least one listener that matches the target group port or any specified port overrides'. Emulator: HTTP 400, code ValidationError, message 'If the target type is ALB, the target must have at least one listener that matches the target group port'.
6. Confirm DescribeTargetHealth on the port-8080 group still lists no target, then CreateListener(Protocol='HTTP', Port=8080) and repeat step 5 — it must now succeed and list the ALB.
7. Re-replay elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected.
