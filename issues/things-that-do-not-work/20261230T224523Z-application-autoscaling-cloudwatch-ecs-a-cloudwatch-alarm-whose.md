Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action|_wait_for#24|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# application-autoscaling__cloudwatch__ecs: a CloudWatch alarm whose AlarmAction is an Application Auto Scaling step-policy ARN never executes that policy, so no scaling activity is recorded and the alarm logs no Action

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1: a metric alarm whose alarm action is an Application Auto Scaling StepScaling policy's PolicyARN does not run the policy when the metric breaches.
AWS: recorded behavior only (the behavior is documented at https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/alarm-actions.html). After PutScalingPolicy registers a StepScaling policy on ServiceNamespace 'ecs', ScalableDimension 'ecs:service:DesiredCount', ResourceId 'service/<cluster>/<service>' and that policy's PolicyARN is set as the alarm's AlarmAction, a breaching datapoint moves the alarm to ALARM and, one evaluation period later, the policy runs: DescribeScalingActivities reports exactly one new activity with StatusCode 'Successful', Description 'Setting desired count to 0.' (fixed text; the target count comes from the step adjustment applied to the current desired count) and Cause 'monitor alarm <alarm name> in state ALARM triggered policy <policy name>' (fixed text around the alarm and policy names taken from the request), the ECS service's desiredCount drops to the stepped value, and DescribeAlarmHistory holds one Action item with HistorySummary 'Successfully executed action <policy ARN>'.
Emulator: the check never completes and the suite reports 'Check timed out after 60.0s'. Hypothesis: the alarm action naming an application-autoscaling scalingPolicy ARN is never executed, so the 360s poll for a new successful scaling activity never finds one and the check is killed. The earlier assertions in the check — the PolicyARN shape 'arn:aws:autoscaling:<region>:<account>:scalingPolicy:<id>:resource/ecs/<resourceId>:policyName/<policyName>' and DescribeScalingPolicies listing it — are the ones that must pass before the wait is reached.
Why: alarm-driven step scaling is the whole point of attaching a policy ARN to an alarm; a client that breaches a threshold and waits for the service to scale in waits forever, sees no scaling activity to audit, and finds no Action entry in the alarm's history.
Fix: the CloudWatch alarm-action dispatch path — an AlarmAction that is an application-autoscaling scalingPolicy ARN must invoke that policy, which in turn must record a scaling activity and adjust the ECS service's desiredCount, and the alarm must log the executed action in its history.
Traces: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 (service heading '### application-autoscaling__cloudwatch__ecs'):
- [mismatch] application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action — 'Check timed out after 60.0s'. The check registers a scalable target and a StepScaling policy for an ECS service wanting one task, sets the alarm's AlarmAction to the returned PolicyARN, puts a breaching datapoint in namespace 'Sim2Real/StepScaling', then waits up to 360s for 'a successful scaling activity from the alarm's policy' and up to 120s for 'an Action item in the alarm history'. Expected afterwards: exactly one activity with Description 'Setting desired count to 0.' and Cause 'monitor alarm <alarm> in state ALARM triggered policy <policy name>', DescribeServices desiredCount [0], and one alarm-history Action item with HistorySummary 'Successfully executed action <PolicyARN>'.
Note: the open issue 20261229T153628Z-application-autoscaling-cloudwatch-ecs-a-target-tracking-policy.md concerns a target-tracking policy's metric-math expression validation and does not carry this check's replay key.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Create an ECS cluster with no container instances and a service with desiredCount 1; RegisterScalableTarget for ServiceNamespace 'ecs', ScalableDimension 'ecs:service:DesiredCount', ResourceId 'service/<cluster>/<service>'.
3. PutScalingPolicy with PolicyType 'StepScaling' stepping the desired count down, and keep the returned PolicyARN.
4. PutMetricAlarm with AlarmActions=[<that PolicyARN>] on a custom metric, then PutMetricData with a breaching datapoint.
5. Poll DescribeScalingActivities and DescribeAlarmHistory: no successful scaling activity is ever recorded, the service's desiredCount never drops, and the alarm history holds no Action item.
