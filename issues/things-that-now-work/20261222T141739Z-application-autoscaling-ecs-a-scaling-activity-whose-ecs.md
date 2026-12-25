Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity
Issue-Key: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity|run#39|AssertionError|assert repaired[0]['StatusCode'] == 'InProgress', (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18

# application-autoscaling__ecs: a scaling activity whose ECS desiredCount cannot be fulfilled settles StatusCode=Successful immediately instead of staying InProgress with the fulfilment-pending StatusMessage

> _Note: this issue was identified against the code base at commit `d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
Cause 1 of 1: DescribeScalingActivities closes an ECS scaling activity as terminal the moment the desiredCount is written, instead of leaving it InProgress until ECS reports the change fulfilled, and it omits the StatusMessage that carries that pending state.

AWS: Smithy (com.amazonaws.applicationautoscaling) ScalingActivity.StatusCode targets enum ScalingActivityStatusCode with values Pending | InProgress | Successful | Overridden | Unfulfilled | Failed; Description is a required XmlString, StatusMessage an optional XmlString, Cause a required XmlString. The model does not state the lifecycle, so for the lifecycle this is recorded behavior only: after a step policy adjusts an ecs:service:DesiredCount target, Application Auto Scaling records an activity whose StatusCode is InProgress for as long as ECS has not fulfilled the new desired count — and on a cluster with no container instances it never can, so the activity never leaves InProgress. In that state the newest activity carries Description `Setting desired count to <N>.` and StatusMessage `Successfully set desired count to <N>. Waiting for change to be fulfilled by <namespace>.`, and Cause names both the CloudWatch alarm and the scaling policy that fired. In those two messages the fixed text is `Setting desired count to `/`.` and `Successfully set desired count to `/`. Waiting for change to be fulfilled by `/`.`; the variable parts are <N>, the new desiredCount taken from the policy's adjustment against the target's current capacity, and <namespace>, the request's ServiceNamespace (`ecs`). The recorded run's `3` is one run's value filling that template, not part of it.

Emulator: the newest activity for the same target is reported as StatusCode `Successful` with Description `Setting desired count to <N>.` — i.e. a terminal success is recorded as soon as the UpdateService call returns, before (and here, without ever) ECS fulfilling the count, and the `Successfully set desired count to <N>. Waiting for change to be fulfilled by ecs.` StatusMessage is not produced. The replay fails at the leg-3 assertion `repaired[0]['StatusCode'] == 'InProgress'` with `the subject's newest activity is [('Successful', 'Setting desired count to 3.')], expected InProgress`.

Why: a client that polls DescribeScalingActivities to find out whether a scale-out actually landed is told the activity succeeded while no task was ever placed. Operators and autoscaling dashboards lose the only signal AWS gives for "the capacity change was requested but the service has not fulfilled it" (and, downstream, for Unfulfilled), so stuck capacity is reported as healthy and the StatusMessage an operator would read to diagnose it is absent.

Fix: the application-autoscaling scaling-activity recorder/state that creates and finalises the activity row for an ecs:service:DesiredCount adjustment — the activity must be opened InProgress with the fulfilment-pending StatusMessage and only be advanced to a terminal StatusCode when the ECS target reports the desired count fulfilled, instead of being stamped Successful at write time.

Related (not covering this cause): open issue 20261214T090036Z-application-autoscaling-ecs-2-net-new-causes-an--r3.md covers the activity Description/placeholder wording on an ECS step-scaling movement, and 20261217T070027Z-application-autoscaling-cloudwatch-ecs-one-alarm-breach-logs.md covers duplicate activity records; neither covers the StatusCode never passing through InProgress or the missing fulfilment-pending StatusMessage.

Traces: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity (leg 3).

## Evidence
Check: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity

AssertionError (run.py line 462 -> check file line 415):
  assert repaired[0]['StatusCode'] == 'InProgress'
  AssertionError: leg 3: the subject's newest activity is [('Successful', 'Setting desired count to 3.')], expected InProgress -- this estate has no container instances, so ECS can never finish fulfilling the new desiredCount and the activity cannot reach a different terminal state

Expected (AWS), newest ScalingActivity for the ecs:service:DesiredCount target after the step policy fires on a cluster with zero container instances:
  StatusCode    = 'InProgress'
  Description   = 'Setting desired count to <N>.'
  StatusMessage = 'Successfully set desired count to <N>. Waiting for change to be fulfilled by ecs.'
  Cause         contains both the alarm name and the policy name that fired

Actual (emulator):
  StatusCode    = 'Successful'
  Description   = 'Setting desired count to <N>.'
  StatusMessage = not the fulfilment-pending wording (the check never got past the StatusCode assertion)

<N> is the new desiredCount derived from the policy adjustment (3 in the recorded run); it is a template slot, not a requirement.

## Steps to Reproduce
1. Create an ECS cluster with NO container instances and an ECS service in it with desiredCount 6.
2. RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=1, MaxCapacity=40).
3. PutScalingPolicy with a StepScaling policy carrying a negative step adjustment (-3), and a CloudWatch LessThanThreshold alarm wired to that policy ARN.
4. Publish a metric value that breaches the alarm threshold so the policy executes and the service's desiredCount moves off 6.
5. Poll DescribeScalingActivities(ServiceNamespace='ecs', ResourceId=<the target>) and read the newest activity.
6. Observe StatusCode 'Successful' with no fulfilment-pending StatusMessage; AWS reports StatusCode 'InProgress' with StatusMessage 'Successfully set desired count to <N>. Waiting for change to be fulfilled by ecs.' because the cluster has no container instances and ECS can never fulfil the count.
