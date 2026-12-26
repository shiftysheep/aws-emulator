Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy
Issue-Key: autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy|run#15|AssertionError|assert elapsed >= min_s - 5, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 590cd3142341111400f462dbb253e39c70f061c2

# autoscaling__ec2__elbv2: a newly registered ALB target is verdicted unhealthy after ~10s, before UnhealthyThresholdCount x HealthCheckIntervalSeconds of health checking can have elapsed

> _Note: this issue was identified against the code base at commit `590cd3142341111400f462dbb253e39c70f061c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the target-group health verdict is served as a canned value, not derived from health checks actually run at the configured cadence.

  AWS:      Smithy (elasticloadbalancingv2): CreateTargetGroup.HealthCheckIntervalSeconds @range 5-300, CreateTargetGroup.UnhealthyThresholdCount (HealthCheckThresholdCount) @range 2-10; DescribeTargetHealth returns TargetHealthDescriptions whose TargetHealth.State is one of initial|healthy|unhealthy|unhealthy.draining|unused|draining|unavailable and whose TargetHealth.Reason is one of the TargetHealthReasonEnum values, documented as 'Elb.RegistrationInProgress'/'Elb.InitialHealthChecking' while State is 'initial' and 'Target.ResponseCodeMismatch' when 'the health checks did not return an expected HTTP code'. A target therefore cannot be moved out of 'initial' into 'unhealthy' before UnhealthyThresholdCount consecutive failed probes have been sent, i.e. not sooner than UnhealthyThresholdCount x HealthCheckIntervalSeconds after registration (the values are taken from the target group as created; the thresholds in this recording are UnhealthyThresholdCount=2 and HealthCheckIntervalSeconds=10, so >= 20s). Until then DescribeTargetHealth reports State 'initial' with Reason 'Elb.InitialHealthChecking'.
  Emulator: DescribeTargetHealth reports State 'unhealthy' with Reason 'Target.ResponseCodeMismatch' about 10.0s after RegisterTargets — less than one UnhealthyThresholdCount x HealthCheckIntervalSeconds window — so the verdict cannot have come from UnhealthyThresholdCount real probes of the health-check path. Failing assertion: 'target marked unhealthy after 10.0s, but unhealthy_threshold=2 x interval=10s requires >= 20s of real health checking'.
  Why:      a client that configures interval/threshold to control how fast a target is taken out of service gets a verdict that ignores both knobs. Code that measures time-to-unhealthy, that expects an 'initial'/'Elb.InitialHealthChecking' window in which the target is still in service, or that tunes thresholds to tolerate transient 404/5xx responses behaves differently against the emulator than against AWS; conversely a target that would need the full window is condemned immediately.
  Fix:      the target-group health evaluator behind DescribeTargetHealth — it must drive state from probes issued every HealthCheckIntervalSeconds and only transition initial->unhealthy after UnhealthyThresholdCount consecutive failures (and healthy after HealthyThresholdCount successes), instead of answering a precomputed state for the registered target.
  Traces:   autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy

Related but not covering it: open issue 20261217T011029Z-autoscaling-ec2-elbv2-2-net-new-causes-createautoscalinggroup.md records that the target group never reported an instance unhealthy at all; here the unhealthy state and reason ARE now reported, but the transition timing is not produced by real health checking, which is a distinct cause.

## Evidence
Expected: with HealthCheckIntervalSeconds=10, UnhealthyThresholdCount=2, HealthCheckPath pointing at a path the instance 404s, DescribeTargetHealth keeps the target in State 'initial' (Reason 'Elb.InitialHealthChecking') for at least UnhealthyThresholdCount x HealthCheckIntervalSeconds (>= 20s here) after RegisterTargets, then reports State 'unhealthy' with Reason 'Target.ResponseCodeMismatch'.
Actual: State 'unhealthy' with Reason 'Target.ResponseCodeMismatch' is already served ~10.0s after RegisterTargets.
Replay output: AssertionError: target marked unhealthy after 10.0s, but unhealthy_threshold=2 x interval=10s requires >= 20s of real health checking (check_autoscaling__ec2__elbv2_alb_health_check_marks_ec2_instance_unhealthy.py line 52).

## Steps to Reproduce
1. Launch an EC2 instance in a default-VPC subnet serving HTTP on port 80.
2. CreateTargetGroup (protocol HTTP, port 80, TargetType instance) with HealthCheckPath set to a path the server 404s on, HealthCheckIntervalSeconds=10, HealthyThresholdCount=2, UnhealthyThresholdCount=2.
3. CreateLoadBalancer (application, internet-facing) and CreateListener on port 80 forwarding to the target group.
4. Note the wall-clock time, call RegisterTargets for the instance on port 80, then poll DescribeTargetHealth until State is 'unhealthy'.
5. Observe the elapsed time: the emulator answers 'unhealthy'/'Target.ResponseCodeMismatch' after ~10s, below the 2 x 10s = 20s the configured threshold and interval require.
