Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy
Issue-Key: autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy|run#15|AssertionError|assert elapsed >= min_s - 5, (
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f64af79e3b69eb2334fd8d09bc710ff2efaf72a8

# autoscaling__ec2__elbv2: a newly registered ALB target is verdicted unhealthy immediately instead of after UnhealthyThresholdCount x HealthCheckIntervalSeconds of real health checking

> _Note: this issue was identified against the code base at commit `f64af79e3b69eb2334fd8d09bc710ff2efaf72a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: DescribeTargetHealth reports a just-registered instance target as unhealthy before the target group could possibly have run the minimum number of health checks, so the unhealthy verdict is a canned answer rather than the result of health checking.

AWS:      Smithy (elasticloadbalancingv2): CreateTargetGroup.HealthCheckIntervalSeconds @range 5..300, UnhealthyThresholdCount/HealthyThresholdCount (HealthCheckThresholdCount) @range 2..10; TargetHealth.Reason documents the initial-state reason codes `Elb.RegistrationInProgress` ("The target is in the process of being registered with the load balancer") and `Elb.InitialHealthChecking` ("The load balancer is still sending the target the minimum number of health checks required to determine its health status"), and the unhealthy reason `Target.ResponseCodeMismatch` ("The health checks did not return an expected HTTP code"). The state machine those reason codes describe is the requirement: after RegisterTargets the target is `initial` while the load balancer probes it, and it can only transition to `unhealthy` once UnhealthyThresholdCount consecutive probes have failed, i.e. no earlier than UnhealthyThresholdCount x HealthCheckIntervalSeconds after health checking starts (for the configuration under test, 2 x 10 s = 20 s). Recorded behavior only for the exact wall-clock schedule; the recording shows the target sitting in `initial` and only flipping to unhealthy once that many intervals have elapsed.
Emulator: the target reports State='unhealthy' with Reason='Target.ResponseCodeMismatch' on the first poll, 10.0 s after RegisterTargets — one interval, half the minimum required by UnhealthyThresholdCount=2 x interval=10 s. The replayed check fails with `AssertionError: target marked unhealthy after 10.0s, but unhealthy_threshold=2 x interval=10s requires >= 20s of real health checking`. The state and reason themselves are right; the transition is simply not gated on consecutive failed probes, which shows the verdict is synthesized at (or immediately after) registration rather than accumulated from probes.
Why:      a client that configures HealthCheckIntervalSeconds and UnhealthyThresholdCount to control how long a target is tolerated before being pulled out of service gets neither setting honoured: the target is condemned after a single notional probe, there is no `initial`/`Elb.InitialHealthChecking` window at all, and any deployment or Auto Scaling flow that relies on the configured grace (ASG ELB health checks, blue/green cutovers, rolling replacements) will evict or replace instances far earlier than AWS would. Equally, a client cannot distinguish "really failing its health check" from "the emulator decided", because the time the verdict takes no longer depends on the configuration.
Fix:      the ELBv2 target-group health evaluator / target-health state for instance targets — it must keep a newly registered target in `initial` (Reason `Elb.RegistrationInProgress`, then `Elb.InitialHealthChecking`) and only move it to `unhealthy` after UnhealthyThresholdCount consecutive failed probes spaced HealthCheckIntervalSeconds apart (and symmetrically to `healthy` after HealthyThresholdCount successes), with DescribeTargetHealth serving whatever that evaluator has accumulated. Note: the open issue 20261217T011029Z-autoscaling-ec2-elbv2-2-net-new-causes-createautoscalinggroup.md covers the opposite defect (a failing target never reported unhealthy at all) for a different check and does not carry this check's replay key; this finding is the timing/threshold gate, not that one.
Traces:   autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy

## Evidence
Expected: after RegisterTargets on a target group with HealthCheckIntervalSeconds=10, UnhealthyThresholdCount=2, HealthyThresholdCount=2 and a HealthCheckPath the instance 404s, DescribeTargetHealth reports State='initial' (Reason 'Elb.RegistrationInProgress' / 'Elb.InitialHealthChecking') and only reports State='unhealthy' with Reason='Target.ResponseCodeMismatch' at least UnhealthyThresholdCount x HealthCheckIntervalSeconds (2 x 10 s = 20 s) after health checking begins.
Actual: DescribeTargetHealth already reports State='unhealthy', Reason='Target.ResponseCodeMismatch' 10.0 s after RegisterTargets — the first poll — i.e. one interval, never two consecutive failed probes. Replay failure: `AssertionError: target marked unhealthy after 10.0s, but unhealthy_threshold=2 x interval=10s requires >= 20s of real health checking` (check_autoscaling__ec2__elbv2_alb_health_check_marks_ec2_instance_unhealthy.py line 52). The threshold/interval values above are the request's; the 10.0 s figure is one run's measurement of a transition that is not gated at all.

## Steps to Reproduce
1. Launch an EC2 instance serving HTTP on port 80 at '/' in a VPC subnet with a security group allowing TCP 80.
2. CreateTargetGroup (TargetType=instance, Protocol=HTTP, Port=80) with HealthCheckPath set to a path the instance 404s on, HealthCheckIntervalSeconds=10, HealthyThresholdCount=2, UnhealthyThresholdCount=2.
3. CreateLoadBalancer (application, internet-facing) across two subnets and CreateListener on port 80/HTTP forwarding to the target group.
4. Record a monotonic timestamp, then RegisterTargets with {Id: <instance-id>, Port: 80}.
5. Poll DescribeTargetHealth every 10 s until the target's State is 'unhealthy', and measure the elapsed time from step 4.
Observed: the target is 'unhealthy' with Reason 'Target.ResponseCodeMismatch' on the first poll (~10 s), never passing through 'initial'. Expected: 'initial' first, and 'unhealthy' no earlier than 20 s (UnhealthyThresholdCount x HealthCheckIntervalSeconds).
