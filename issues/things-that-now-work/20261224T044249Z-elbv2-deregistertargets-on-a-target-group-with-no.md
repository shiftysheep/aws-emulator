Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deregister-target-draining-honors-delay
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deregister-target-draining-honors-delay|run#32|AssertionError|assert "draining" not in ctrl_states, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: dceaa425fc5f7b878b8c29137234ded1afe90906

# elbv2: DeregisterTargets on a target group with no load balancer puts the target into 'draining' for deregistration_delay instead of removing it immediately

> _Note: this issue was identified against the code base at commit `dceaa425fc5f7b878b8c29137234ded1afe90906`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeregisterTargets

## Description
Cause 1 of 1: DeregisterTargets applies deregistration_delay.timeout_seconds to a target group that no load balancer uses, so the target is reported as 'draining' instead of being deregistered at once.

AWS:      Smithy, elasticloadbalancingv2 — DescribeTargetHealth returns TargetHealth.State from TargetHealthStateEnum = initial | healthy | unhealthy | unhealthy.draining | unused | draining | unavailable, with Reason from TargetHealthReasonEnum (Target.DeregistrationInProgress, Target.NotInUse, Target.NotRegistered, ...). 'draining' exists only to let in-flight connections from a load balancer finish: AWS applies deregistration_delay.timeout_seconds only while a load balancer actually routes to the group (connection draining, https://docs.aws.amazon.com/elasticloadbalancing/latest/application/edit-target-group-attributes.html). For a target group with NO associated load balancer there is nothing in flight, so DeregisterTargets takes effect immediately: the target leaves the registered set and DescribeTargetHealth stops listing it (or reports Target.NotRegistered), and it is never reported as 'draining'. Recorded behavior confirms this: the same check's attached-load-balancer arm, which requires the target to stay registered for at least the configured 60 s, PASSES — only the unattached control arm diverges.

Emulator: after DeregisterTargets on a TargetType=ip group created with no load balancer and deregistration_delay.timeout_seconds set, every DescribeTargetHealth reading for the target reports State 'draining' for the whole configured delay before the target finally disappears. The check's state log is ['draining' x20, None] (polled every 3 s), and the assertion fails with: AssertionError: target in a target group with no load balancer entered draining: ['draining', ..., None].

Why:     a client that resets or rebuilds a target group that is not attached to a load balancer (a blue/green prepare step, a teardown, an idempotent 'deregister everything then register the desired set' reconciler) sees its deregistered targets linger for the whole delay. Any reconciler that waits for the registered set to equal exactly what it registered blocks for up to deregistration_delay.timeout_seconds (300 s by default) or never converges, and a client cannot distinguish a genuinely draining in-use target from one in a group nothing routes to.

Fix:     the elbv2 DeregisterTargets handler and the target-group target-state machine behind DescribeTargetHealth: the draining timer must be entered only when a load balancer/listener currently routes to the group; with no association the target must be dropped from the group's registered set immediately.

Traces:  elbv2.deregister-target-draining-honors-delay. The same emulator behavior also blocks ec2__elbv2.albos-setup-reregistration-converges-to-the-stale-pair-on-every-run, filed separately because it is reported under a different service heading.

## Evidence
Suite report, ### elbv2:
  #### [mismatch] elbv2.deregister-target-draining-honors-delay
  File "check_elbv2_deregister_target_draining_honors_delay.py", line 382, in run
    assert "draining" not in ctrl_states, (
  AssertionError: target in a target group with no load balancer entered draining: ['draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', 'draining', None]

Expected: for a target group with no associated load balancer, DeregisterTargets removes the target at once — DescribeTargetHealth never reports TargetHealth.State 'draining' for it; the observed sequence of states contains no 'draining' entry before the target stops being listed.
Actual: every poll for the length of deregistration_delay.timeout_seconds reports State 'draining', and only then does the target leave the group.
Note: the in-use arm of the same check (target attached via a listener must stay registered at least deregistration_delay.timeout_seconds) passed, so the delay itself is honoured — the defect is applying it with no load balancer attached.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the ec2 and elbv2 clients.
2. Create a VPC with two subnets in distinct AZs.
3. CreateTargetGroup with TargetType='ip', Protocol='HTTP', Port=80, VpcId=<vpc>. Do NOT create a load balancer or listener for it.
4. ModifyTargetGroupAttributes setting deregistration_delay.timeout_seconds=60 and confirm it round-trips via DescribeTargetGroupAttributes.
5. RegisterTargets with one unused in-CIDR address on port 80 and poll DescribeTargetHealth until it appears.
6. DeregisterTargets that target, then poll DescribeTargetHealth every 3 s until the target is no longer listed, recording TargetHealth.State on each poll.
7. Observe each poll reports 'draining' for the full 60 s. AWS lists no 'draining' state here: the target is gone on the first poll after DeregisterTargets.
