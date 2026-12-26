Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.create-group-with-an-ip-target-group-rejected autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on
Issue-Key: autoscaling__ec2__elbv2.create-group-with-an-ip-target-group-rejected|_refusal#17|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on|_poll#32|AssertionError|raise AssertionError(f"{what} not seen within {budget_s:.0f}s; last read {last!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# autoscaling__ec2__elbv2: 2 net-new causes — CreateAutoScalingGroup accepts an ip-type target group, and ELB health does not mark an instance unhealthy

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Two independent root causes where Auto Scaling meets ELBv2.

Cause 1 of 2: an ip-type target group is accepted in TargetGroupARNs.
  AWS:      recorded behavior only. An Auto Scaling group registers instances, so CreateAutoScalingGroup refuses a target group whose TargetType is 'ip' with code ValidationError and the message "Provided Target Group '<target-group-arn>' has invalid target type. Please ensure all provided Target Groups have target type of instance." — the ARN is taken from the request, the rest is fixed text — and no group is created (DescribeAutoScalingGroups lists none).
  Emulator: returns HTTP 200 (content-length 279) and creates the group.
  Why:      a group that can never register its instances is created; the caller only discovers the mismatch when scaling silently fails to attach targets.
  Fix:      CreateAutoScalingGroup validation — resolve each TargetGroupARN and reject any whose TargetType is not 'instance'.
  Traces:   autoscaling__ec2__elbv2.create-group-with-an-ip-target-group-rejected

Cause 2 of 2: an ELB-unhealthy instance is never reported unhealthy by its target group.
  AWS:      recorded behavior only. An instance that fails its target group's health check reports an unhealthy TargetHealth in DescribeTargetHealth; the Auto Scaling group keeps it until ELB health checks are added to HealthCheckType, and only then replaces it.
  Emulator: the target group never reports the instance unhealthy — the check reads False for the whole wait — so the ELB-health-check dependence cannot be observed.
  Why:      an unhealthy instance stays 'healthy' to every consumer, so neither ELB routing nor Auto Scaling replacement behaves as the caller configured.
  Fix:      the target-group health evaluator for instance targets (and the Auto Scaling health-check-type integration that reads it).
  Traces:   autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on

## Evidence
Cause 1: 'AssertionError: the request was expected to be refused but returned {ResponseMetadata: {HTTPStatusCode: 200, content-length: 279}}'; expected ('ValidationError', "Provided Target Group '<arn>' has invalid target type. Please ensure all provided Target Groups have target type of instance.").
Cause 2: 'AssertionError: the target group reporting the instance unhealthy not seen within 5s; last read False'.

## Steps to Reproduce
Cause 1: create a target group with TargetType='ip' and call CreateAutoScalingGroup with that ARN in TargetGroupARNs. Cause 2: attach an instance-type target group to an Auto Scaling group, make the instance fail its health check, and poll DescribeTargetHealth for an unhealthy state before and after adding 'ELB' to the group's HealthCheckType.
