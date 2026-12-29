Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.health-check-transitions-to-unhealthy-with-reason
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.health-check-transitions-to-unhealthy-with-reason|run#29|AssertionError|assert elapsed >= min_s - 5, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: b522b390b3e919458bc4575430b9d7de77e6b682

# elbv2: an ALB-attached ip target is verdicted unhealthy in ~3 s, long before UnhealthyThresholdCount x HealthCheckIntervalSeconds of consecutive failed checks

> _Note: this issue was identified against the code base at commit `b522b390b3e919458bc4575430b9d7de77e6b682`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the target-group health machine reaches its unhealthy verdict without waiting for UnhealthyThresholdCount consecutive failed checks spaced HealthCheckIntervalSeconds apart (failing check: elbv2.health-check-transitions-to-unhealthy-with-reason).

AWS: Smithy (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10) models TargetGroup.UnhealthyThresholdCount as "The number of consecutive health check failures required before considering the target unhealthy" and TargetGroup.HealthCheckIntervalSeconds as "The approximate amount of time, in seconds, between health checks of an individual target". Those two members therefore define a floor on how fast a verdict can appear: with UnhealthyThresholdCount=N and HealthCheckIntervalSeconds=I, a target that starts failing cannot be reported unhealthy before roughly N x I seconds after the health checker starts probing it (here N=2, I=5 => >= 10 s from the moment the group is attached to a listener). Recorded behavior matches: an in-VPC IP with nothing listening goes unused/Target.NotInUse -> initial/Elb.RegistrationInProgress -> unhealthy/Target.Timeout, with the unhealthy verdict arriving no sooner than that product.

Emulator: the states and reason codes are produced, but the verdict lands after ~3 s — faster than one check interval, let alone two consecutive failures. Replay detail, verbatim: "AssertionError: declared unhealthy after 3.0s but UnhealthyThresholdCount=2 x interval=5s requires >= 10s". Hypothesis (stated by neither the model nor any recorded response): the health evaluator decides from a single synchronous probe (or from the target's reachability at registration time) and ignores the configured interval and threshold counters entirely, rather than accumulating consecutive failures on a timer.

Why: the whole point of configuring UnhealthyThresholdCount and HealthCheckIntervalSeconds is to control how long a flapping or slow target is tolerated before it is withdrawn. A client that tunes those values to damp flapping, or that measures time-to-withdrawal (deployment gates, rollout/rollback timing, ASG ELB-health-check grace periods), observes a withdrawal the real service would not have made yet; conversely a target that would have recovered within its grace window is dropped immediately. Numbers written in a template have no effect against this emulator.

Fix: the ELBv2 target-group health evaluation behind DescribeTargetHealth (the health checker state per registered target) — probe on a HealthCheckIntervalSeconds schedule, keep a consecutive-failure counter per target, and only flip State to 'unhealthy' (Reason Target.Timeout / Target.FailedHealthChecks) once that counter reaches UnhealthyThresholdCount; symmetrically for HealthyThresholdCount. Everything else this check asserts already holds: unused/Target.NotInUse while unattached, initial/Elb.RegistrationInProgress on attach, and the terminal unhealthy verdict with a Reason and Description.

Related but NOT covering this cause: open issue 20261225T155839Z-autoscaling-ec2-elbv2-a-newly-registered-alb-target--r2.md reports the same threshold-floor defect for the autoscaling__ec2__elbv2 group's instance target (~10 s against its own threshold x interval) and carries that check's replay key, not this one; this check exercises an ip-type target group created directly against elbv2 with interval 5 s / threshold 2 and is unowned.

Traces: elbv2.health-check-transitions-to-unhealthy-with-reason.

## Evidence
Expected (AWS): with a target group created TargetType='ip', HealthCheckProtocol='HTTP', HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, HealthyThresholdCount=2, UnhealthyThresholdCount=2, an in-VPC address with nothing listening is reported by DescribeTargetHealth as State 'unhealthy' with Reason 'Target.Timeout' (or 'Target.FailedHealthChecks') and a non-empty Description, and that verdict appears no earlier than UnhealthyThresholdCount x HealthCheckIntervalSeconds = 10 s after the group is attached to a listener.

Actual (emulator), verbatim from the replay: AssertionError: declared unhealthy after 3.0s but UnhealthyThresholdCount=2 x interval=5s requires >= 10s

(The 3.0 s is this run's measurement; the requirement is the N x I floor derived from the request's own UnhealthyThresholdCount and HealthCheckIntervalSeconds, not any particular number of seconds.) The state sequence and reason codes before that point are correct — unused/Target.NotInUse while unattached, then initial/Elb.RegistrationInProgress — so only the threshold/interval accounting diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout; pick the run VPC and two available AZ subnets.
2. CreateTargetGroup(TargetType='ip', Protocol='HTTP', Port=80, VpcId=<vpc>, HealthCheckProtocol='HTTP', HealthCheckPort='80', HealthCheckPath='/', HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, HealthyThresholdCount=2, UnhealthyThresholdCount=2, Matcher={'HttpCode':'200'}).
3. RegisterTargets with an address inside the first subnet's CIDR that no interface holds, port 80; poll DescribeTargetHealth until State='unused' (Reason 'Target.NotInUse').
4. CreateLoadBalancer(Type='application', Scheme='internal', Subnets=[both subnets]), wait for State.Code 'active', then CreateListener(Port=80, Protocol='HTTP', DefaultActions=[forward -> the target group]). Record the time of the CreateListener call.
5. Poll DescribeTargetHealth(TargetGroupArn=<tg>, Targets=[<the ip target>]) every second until State is one of healthy/unhealthy/unavailable and measure the elapsed time since step 4.
   -> AWS: 'unhealthy' with Reason 'Target.Timeout' no earlier than 2 x 5 = 10 s.
   -> Emulator: 'unhealthy' after ~3 s, i.e. before even one check interval x threshold has elapsed.
