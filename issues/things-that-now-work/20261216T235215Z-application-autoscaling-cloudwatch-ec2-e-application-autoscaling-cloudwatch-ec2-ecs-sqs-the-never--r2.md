Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__cloudwatch__ec2__ecs__sqs: the never-fed-alarm vs fed-twin step-scaling differential still reaches no verdict — the check is killed at its 600 s budget

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1 — the differential between a step policy whose alarm is never fed and its fed twin never becomes observable.
AWS: an alarm over a metric that is never published stays INSUFFICIENT_DATA and its step policy never fires, while the twin alarm fed a breaching SQS-backed metric transitions to ALARM and its step policy moves the ECS service's desiredCount, recorded as a Successful scaling activity (recorded behavior).
Emulator: the check's process outlived its 600 s budget and was killed — neither leg reaches a verdict, so the never-fed/fed differential cannot be observed.
Why: a client cannot distinguish an idle policy from a firing one; code that waits on an alarm state or on a scaling activity for the fed leg never completes.
Fix: the alarm-state evaluation for a metric with no datapoints plus the alarm -> step-policy execution path, and whichever call in the chain does not settle. The open issue 20261216T201249Z-application-autoscaling-cloudwatch-ec2-e-application-autoscaling-cloudwatch-ec2-ecs-sqs-the-never-aaa5b5.md describes the same scenario and is still open; this replay confirms it remains failing on the same check.
Traces: the failing check below.

## Evidence
Error: the check timed out: its process outlived its 600s budget and was killed. Expected: the never-fed alarm holding INSUFFICIENT_DATA with no scaling activity, and the fed twin's policy recording a Successful activity that moved desiredCount.

## Steps to Reproduce
Replay check application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales: stand up the ECS service and SQS-backed metric, register the ecs:service:DesiredCount target, put two StepScaling policies with alarms, feed only one metric, then poll both alarm states and DescribeScalingActivities.
