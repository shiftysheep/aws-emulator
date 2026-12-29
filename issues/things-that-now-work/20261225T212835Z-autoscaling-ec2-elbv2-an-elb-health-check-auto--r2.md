Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.asg-waits-for-elb-healthy-before-marking-instance-inservice
Issue-Key: autoscaling__ec2__elbv2.asg-waits-for-elb-healthy-before-marking-instance-inservice|_poll_until#19|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: c0333aa8dd667117c2c114d9a04a8ffa1b06c206

# autoscaling__ec2__elbv2: an ELB-health-check Auto Scaling group never puts its launched instance InService, so the ASG↔target-group binding flow reaches no verdict

> _Note: this issue was identified against the code base at commit `c0333aa8dd667117c2c114d9a04a8ffa1b06c206`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAutoScalingGroups

## Description
Cause 1 of 1: with HealthCheckType=ELB, the group's launched instance never reaches LifecycleState `InService` and the target group's health never converges, so the whole flow is killed at its budget with nothing graded.

  AWS: an Auto Scaling group whose HealthCheckType is ELB does not wait on the load balancer to mark a new instance InService — InService reflects EC2 launch success, so DescribeAutoScalingGroups reports the instance with LifecycleState `InService` well inside the health-check grace period, DescribeInstances reports that instance's State.Name as `running`, and, independently and afterwards, elbv2 DescribeTargetHealth for the registered target converges on TargetHealth.State `healthy` once the target answers its health check. (Recorded behavior only: no Smithy constraint states the timing; the recording shows the group reporting the instance within a short poll and the target turning healthy afterwards. AWS documents the ELB health-check grace period at https://docs.aws.amazon.com/autoscaling/ec2/userguide/health-checks-grace-period.html.)

  Emulator: the check is killed after 60.0 s with no assertion reached. The flow polls DescribeAutoScalingGroups for the group's Instances list and then for that instance's LifecycleState == 'InService'; neither predicate is satisfied inside the budget, so the EC2 `running` read-back and the DescribeTargetHealth convergence to `healthy` are never exercised at all.

  Why: a client that creates an ELB-health-check group and waits for capacity waits forever — no instance is ever reported InService, so no scaling, no registration and no health transition is observable. Nothing distinguishes this from the Auto Scaling service being unavailable.

  Fix: the Auto Scaling group lifecycle in the autoscaling crate — the launch path that moves a group member from Pending to InService under HealthCheckType=ELB (and the target registration/health propagation that follows it), so the group settles inside a client session. The open issue 20261225T155839Z-autoscaling-ec2-elbv2-a-newly-registered-alb-target--r2.md covers the sibling check `alb-health-check-marks-ec2-instance-unhealthy`; it does not carry this check, which never answers rather than answering wrongly. Hypothesis: the InService transition is gated on an ELB health signal the emulator never produces; AWS's documented behavior is that it is not gated on the load balancer at all.

  Traces: autoscaling__ec2__elbv2.asg-waits-for-elb-healthy-before-marking-instance-inservice.

## Evidence
Expected: DescribeAutoScalingGroups lists at least one instance for the group within ~60 s; that instance's LifecycleState becomes 'InService' within ~60 s (it is not gated on the load balancer); ec2 DescribeInstances reports its State.Name as 'running'; elbv2 DescribeTargetHealth for the target then reports TargetHealth.State 'healthy' within ~120 s.

Actual: 'Check timed out after 60.0s' — the check's process was killed before any of those assertions ran, so the group never reported an InService member.

## Steps to Reproduce
Against the emulator: create a security group and launch template in the default VPC, create an elbv2 target group and an internal load balancer with a listener forwarding to it, then create an Auto Scaling group over the launch template with HealthCheckType='ELB', the target group attached, and desired capacity 1. Poll autoscaling DescribeAutoScalingGroups for the group's Instances and for the member's LifecycleState reaching 'InService', then ec2 DescribeInstances for State.Name == 'running', then elbv2 DescribeTargetHealth for TargetHealth.State == 'healthy'. The group never reports an InService member inside the client's budget.

Replay: run the behavioral suite and re-replay autoscaling__ec2__elbv2.asg-waits-for-elb-healthy-before-marking-instance-inservice.
