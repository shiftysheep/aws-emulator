Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on
Issue-Key: autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on|_poll#32|AssertionError|raise AssertionError(f"{what} not seen within {budget_s:.0f}s; last read {last!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 7bc84f117e02c8c51c53845dfbc05666f65ff2e7

# autoscaling__ec2__elbv2: an ASG-launched instance target never reaches TargetHealth state 'unhealthy', so the EC2-vs-ELB health-check-type difference is unobservable

> _Note: this issue was identified against the code base at commit `7bc84f117e02c8c51c53845dfbc05666f65ff2e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1 (failing check: autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on): an EC2 instance that an Auto Scaling group registered into an ELBv2 target group through TargetGroupARNs is never reported with TargetHealth.State 'unhealthy' by DescribeTargetHealth, even though nothing listens on the target group's traffic/health port, so the whole scenario this check grades — a group whose HealthCheckType is EC2 keeps a target-unhealthy instance while an ELB-type group on the SAME target group replaces its own, and replaces it only once its own type is set to ELB — can never be observed.

AWS: Smithy (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10) models com.amazonaws.elasticloadbalancingv2#TargetHealthStateEnum = [initial, healthy, unhealthy, unhealthy.draining, unused, draining, unavailable] and TargetHealth.Reason = TargetHealthReasonEnum, whose documentation states that a target in state 'initial' carries reason Elb.RegistrationInProgress or Elb.InitialHealthChecking, and that a target in state 'unhealthy' carries one of Target.ResponseCodeMismatch, Target.Timeout, Target.FailedHealthChecks or Elb.InternalError. On AWS, an instance target registered in an HTTP target group configured HealthCheckProtocol=HTTP, HealthCheckPath=/, HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, UnhealthyThresholdCount=2 with NOTHING listening on port 80 leaves 'initial' and settles in 'unhealthy' with Reason 'Target.FailedHealthChecks' (connection refused) or 'Target.Timeout' after the configured number of consecutive failed probes. Per the ASG health-checks documentation cited by the check (https://docs.aws.amazon.com/autoscaling/ec2/userguide/health-checks-overview.html), a group created with no HealthCheckType reports 'EC2' and ignores the load balancer's verdict, so it keeps that instance InService/Healthy indefinitely, while a group whose HealthCheckType is 'ELB' marks it Unhealthy, terminates it and launches a replacement; setting the first group's HealthCheckType to 'ELB' then makes it terminate that same instance too. The per-step timing values are recorded behavior only.

Emulator: the poll `_target_state(elb, tg_arn, instance_id) == "unhealthy"` never becomes true for the instance the group launched — the replay reports `AssertionError: the target group reporting the instance unhealthy not seen within 5s; last read False`. The helper reads DescribeTargetHealth(TargetGroupArn, Targets=[{Id: i-..., Port: 80}]) and returns TargetHealthDescriptions[0].TargetHealth.State, or None when the list is empty, so the emulator is either not registering the ASG's instances into the target group named in TargetGroupARNs at all (empty TargetHealthDescriptions) or holding them in a non-'unhealthy' state (e.g. permanently 'healthy'/'initial'/'unused') while no process is listening on the health-check port. Hypothesis (stated by neither the model nor any response captured in this run, since the state actually returned was not recorded): the target group's health-check evaluation never runs against instance-type targets launched by Auto Scaling, so no state transition out of the registration state ever happens. Note that the poll's budget had been clamped to its 5s floor by the time it was reached (the check's own `_within` helper reduces each wait to `max(5, min(wanted, time_left - 180))`), so the observation is 'no unhealthy state within the remaining budget'; what follows it in the check — the ASG hold/replace differential — was therefore never reached either.

Why: a client relying on AWS behavior uses target-group health as the authority for instance replacement. Against this emulator DescribeTargetHealth never contradicts a dead target, so an ASG with HealthCheckType=ELB never replaces a broken instance, autoscaling runbooks and deployment gates that wait for 'unhealthy' hang forever, and the EC2-vs-ELB health check type distinction — the very reason the field exists — has no observable effect.

Fix: the ELBv2 target-group health evaluation and state machine behind DescribeTargetHealth (registration -> initial -> healthy/unhealthy with the modeled Reason/Description), including targets registered implicitly by an Auto Scaling group's TargetGroupARNs; and the Auto Scaling group health state that consumes it (Instance.HealthStatus and the terminate-and-replace path taken only when HealthCheckType is ELB).

Traces: behavioral check autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on (verdict mismatch). Open issues about ELBv2 target health that do NOT carry this check and so do not cover it: 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md (ip-type targets).

## Evidence
Expected (AWS): after both groups report one InService instance on a target group with HealthCheckProtocol=HTTP, HealthCheckPath=/, interval 5s, timeout 2s, UnhealthyThresholdCount=2 and nothing listening on port 80, DescribeTargetHealth(TargetGroupArn, Targets=[{Id:<instance-id>, Port:80}]) returns one TargetHealthDescription whose TargetHealth.State is 'unhealthy' with Reason 'Target.FailedHealthChecks' (or 'Target.Timeout'). The EC2-type group then keeps exactly [(<instance-id>, 'InService', 'Healthy')] throughout, while the ELB-type group on the same target group terminates its own instance and brings a different InService instance; after UpdateAutoScalingGroup(HealthCheckType='ELB', HealthCheckGracePeriod=0) on the first group, DescribeAutoScalingGroups reports it type 'ELB' and the instance reaches EC2 state 'terminated' and leaves the group's Instances list.

Actual (emulator): the first observation already fails. Replay detail, verbatim:
  [mismatch] autoscaling__ec2__elbv2.group-keeps-an-elb-unhealthy-instance-until-elb-health-checks-are-on
  AssertionError: the target group reporting the instance unhealthy not seen within 5s; last read False
('last read False' is the predicate `_target_state(...) == "unhealthy"`, i.e. the state read was either absent — no TargetHealthDescriptions row for that instance — or any state other than 'unhealthy'.) The requirement is the state vocabulary and the transition itself (an instance target with no listener on the health-check port must reach 'unhealthy' with an unhealthy-class Reason, and an ELB-type group must then replace it while an EC2-type group must not). The instance id, target group ARN, group names and the concrete poll duration any one run mints are values of that run and are not part of the requirement.

## Steps to Reproduce
1. CreateLaunchTemplate for a t3.micro AL2023 instance with no public IP in a VPC security group, in a region/zone pair offering that type.
2. CreateTargetGroup(Protocol=HTTP, Port=80, TargetType=instance, HealthCheckProtocol=HTTP, HealthCheckPath=/, HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, HealthyThresholdCount=2, UnhealthyThresholdCount=2) in that VPC.
3. CreateLoadBalancer (application, internal, two subnets) and CreateListener(HTTP:80) forwarding to the target group; poll DescribeLoadBalancers until State.Code == 'active'.
4. CreateAutoScalingGroup twice on that launch template with MinSize=MaxSize=DesiredCapacity=1, TargetGroupARNs=[tg], HealthCheckGracePeriod=0 — once with no HealthCheckType (expect 'EC2') and once with HealthCheckType='ELB'.
5. Poll DescribeAutoScalingGroups until each group lists one InService instance.
6. Nothing listens on port 80 on either instance. Poll DescribeTargetHealth(TargetGroupArn, Targets=[{Id:<the EC2-type group's instance>, Port:80}]) for TargetHealth.State == 'unhealthy'.
   -> AWS: 'unhealthy' with Reason 'Target.FailedHealthChecks'/'Target.Timeout'. Emulator: never observed; the predicate stays false (last read False).
7. While polling, assert the EC2-type group still holds [(<instance-id>, 'InService', 'Healthy')] and that the ELB-type group has terminated its own instance and has a different one InService.
8. UpdateAutoScalingGroup(the EC2-type group, HealthCheckType='ELB', HealthCheckGracePeriod=0) and poll until that instance reaches EC2 state 'terminated' and leaves the group's Instances list.
