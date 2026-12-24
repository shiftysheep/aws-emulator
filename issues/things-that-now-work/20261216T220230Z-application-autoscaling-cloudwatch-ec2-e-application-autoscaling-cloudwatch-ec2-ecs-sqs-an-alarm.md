Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# application-autoscaling__cloudwatch__ec2__ecs__sqs: an alarm-driven step scaling policy never produces a scaling activity, so the check never completes

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy / DescribeScalingActivities

## Description
Cause 1 of 1: a step scaling policy attached to a CloudWatch alarm that is driven into ALARM never yields a scaling activity naming that alarm and policy.

AWS: recorded behaviour only (Application Auto Scaling scaling activities are not modelled beyond DescribeScalingActivities' shape). An alarm that is never fed data stays INSUFFICIENT_DATA and drives no scaling, while its twin, fed metric data that breaches the threshold, goes to ALARM and Application Auto Scaling records a scaling activity whose Cause names the breaching alarm and whose activity names the scaling policy.

Emulator: the fed twin never produced a matching scaling activity; the check polled for `a scaling activity naming the repaired alarm` and its process outlived the 600s budget and was killed, so neither the activity nor the Cause text was ever observed.

Why: a client that scales an ECS service from a CloudWatch alarm sees the alarm change state but no capacity change and no activity record, so autoscaling appears silently dead and the negative control (the never-fed alarm) cannot be distinguished from the positive one.

Fix: the Application Auto Scaling scaling-policy evaluation path — the alarm-to-policy binding that must record a scaling activity (with the Cause naming the alarm) when the alarm transitions to ALARM.

Traces: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales.

## Evidence
Expected: DescribeScalingActivities eventually lists an activity whose Cause names the breaching alarm and the step scaling policy, while the never-fed alarm's target stays untouched.
Actual: no such activity within the check's budget — 'the check timed out: its process outlived its 600s budget and was killed' while waiting on 'a scaling activity naming the repaired alarm'.

## Steps to Reproduce
1. Register an ECS service as a scalable target and PutScalingPolicy with a StepScaling policy.
2. Create two CloudWatch alarms on the policy; feed metric data breaching the threshold to one and nothing to the other.
3. Poll DescribeScalingActivities for an activity whose Cause names the fed alarm: none appears (the other alarm correctly stays INSUFFICIENT_DATA).
