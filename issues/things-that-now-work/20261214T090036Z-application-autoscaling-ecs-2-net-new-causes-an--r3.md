Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it application-autoscaling__ecs.step-scaling-exact-bound-picks-the-step-farther-from-the-threshold-on-both-sides application-autoscaling__ecs.step-scaling-scale-in-cooldown-suppresses-then-permits
Issue-Key: application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it|run#22|AssertionError|assert first_activity['Description'] == f'Setting desired count to {expected_first}.', (
Issue-Key: application-autoscaling__ecs.step-scaling-exact-bound-picks-the-step-farther-from-the-threshold-on-both-sides|run#12|AssertionError|assert scaled and {a['Description'] for a in scaled} == {
Issue-Key: application-autoscaling__ecs.step-scaling-scale-in-cooldown-suppresses-then-permits|run#37|AssertionError|assert cooldown_from > first[0]['StartTime'], (
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f977163d69fc4e3610543b1959bc79295d370547

# application-autoscaling__ecs: 2 net-new causes — an ECS step-scaling movement publishes the 'Attempting to scale due to alarm triggered' placeholder beside the real activity, and a fulfilled activity's EndTime equals its StartTime so no cooldown window can be derived

> _Note: this issue was identified against the code base at commit `f977163d69fc4e3610543b1959bc79295d370547`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
2 net-new root causes in the ScalingActivity records Application Auto Scaling publishes for ECS (`ecs:service:DesiredCount`) step-scaling movements, reproduced by 3 failing behavioral checks. In all three the desiredCount movements themselves are CORRECT; only the activity records diverge. Both causes must be closed before this issue is submitted.

Cause 1 of 2: an ECS step-scaling movement that DID move desiredCount publishes an activity whose Description is the fixed string 'Attempting to scale due to alarm triggered', beside (or ahead of) the real 'Setting desired count to <N>.' record.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#ScalingActivity): `Description` is @required XmlString, "A simple description of what action the scaling activity intends to accomplish"; `Cause` is @required, "A simple description of what caused the scaling activity to happen"; `NotScaledReasons` is "Only available when IncludeNotScaledActivities is set to true". So the alarm/policy attribution belongs in `Cause` and the capacity set belongs in `Description`. Recorded behavior for the wording: one delivered movement on an ECS scalable target produces exactly ONE scaled activity (no `NotScaledReasons`) whose Description is the template `Setting desired count to <N>.` — fixed text `Setting desired count to `, the variable part <N> being the desiredCount actually set (the step adjustment clamped into the registered Min/MaxCapacity), and a trailing `.`. `Attempting to scale due to alarm triggered` is AWS's Description only for a NOT-SCALED activity, one that carries NotScaledReasons and moved nothing.
  Emulator: for one movement it publishes a second scaled record (no NotScaledReasons) whose Description is the literal `Attempting to scale due to alarm triggered`, with the same Cause as the real record — so a client filtering to non-not-scaled activities sees two, and the one it reads first (newest, or first with an EndTime) can be the placeholder.
  Why:      a client cannot learn from the activity log what the ECS service did, nor count scaling events: counts double per breach and the record naming the delivered desiredCount is not the one a client reads first. The placeholder also breaks the delivered-vs-not-scaled contract DescribeScalingActivities is built around, and in the cooldown checks the activity a client must read to derive the cooldown window is the placeholder, so cooldown arithmetic is driven off the wrong record.
  Fix:      the alarm-driven step-scaling execution path that appends activities to this service's state (the capacity-change/activity recorder), not the reporting handler: one movement appends exactly one scaled activity, Description rendered from the ECS dimension's property phrasing (`desired count`) and the desiredCount actually set, with the alarm and policy in Cause; the placeholder text only on records that also carry NotScaledReasons.
  Traces:   failing checks application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it, application-autoscaling__ecs.step-scaling-exact-bound-picks-the-step-farther-from-the-threshold-on-both-sides. Components previously identified for this path: services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/src/state.rs (the capacity-change/activity recorder) and src/ops/describe_scaling_activities.rs.
  Note: this is the ECS-heading instance of the same wording defect reported for the custom-resource/dynamodb namespaces under the `application-autoscaling` heading in the companion issue filed in this sweep; the resolved issues 20261205T182007Z-application-autoscaling-ecs-application-autoscaling-2-net-new-causes-step-scaling.md and 20261130T200003Z-application-autoscaling-ecs-a-scaling-action-records-only.md claimed this path fixed (the latter in the opposite direction, asking for the placeholder to be ADDED as a companion record), but the placeholder is present in this checkout at replay time, so it is filed again here.

Cause 2 of 2: a fulfilled ECS scaling activity reports EndTime exactly equal to its StartTime, so the cooldown window derived from EndTime starts at the instant the activity began.
  AWS:      Smithy: ScalingActivity.StartTime (@required, TimestampType) is "The Unix timestamp for when the scaling activity began" and EndTime (optional, TimestampType) is "The Unix timestamp for when the scaling activity ended". An ECS ChangeInCapacity activity stays InProgress until ECS has actually reconciled to the new desiredCount and only then becomes Successful with an EndTime, so recorded behavior is EndTime strictly LATER than StartTime (the span of the reconciliation). The step-scaling documentation makes that EndTime load-bearing: the cooldown period that blocks further scale-in starts when the preceding scaling activity ends, so the window is EndTime + the policy's Cooldown.
  Emulator: the activity reports EndTime == StartTime to the microsecond (replay saw both members as the identical instant), i.e. the activity is stamped as beginning and ending in the same moment the engine wrote desiredCount, with no reconciliation span.
  Why:      every client that derives the cooldown window from the activity log computes a window that opens too early by the whole fulfilment duration, so a scale-in the emulator should still be suppressing is treated as permitted (and conversely, tests and operators cannot tell a fulfilled activity from an instantaneous one). It also makes the InProgress -> Successful transition unobservable in the timestamps, even where StatusCode does transition.
  Fix:      the state that stamps a scaling activity terminal — EndTime must be stamped when the capacity change is actually fulfilled by the downstream service (ECS reporting the new desiredCount), not reused from the StartTime stamped when the activity was appended.
  Traces:   failing check application-autoscaling__ecs.step-scaling-scale-in-cooldown-suppresses-then-permits.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 143/150 passed, 7 mismatched, 0 errored, bootstrap_signal false. Service heading `### application-autoscaling__ecs`: 15/18, 3 failed — all three below. None marked ALREADY FILED or OWNED by.

Cause 1 —
[mismatch] application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it (leg 1 moved desiredCount 4 -> 6 correctly; the check then reads the first activity carrying an EndTime, which is where the cooldown starts):
  Expected (AWS): first_activity['Description'] == 'Setting desired count to <expected_first>.'
  Actual: AssertionError: leg 1: the activity described itself as 'Attempting to scale due to alarm triggered'
[mismatch] application-autoscaling__ecs.step-scaling-exact-bound-picks-the-step-farther-from-the-threshold-on-both-sides (the desiredCount landed on 9, the correct value for the selected step):
  Expected (AWS): the set of Descriptions over records with no NotScaledReasons == {'Setting desired count to 9.'}
  Actual: AssertionError: out-on-bound: the target reports scaling activities ['Setting desired count to 9.', 'Attempting to scale due to alarm triggered'], expected only "Setting desired count to 9."
  The fixed template is `Setting desired count to ` … `.`; 9 and the leg-1 value are the desiredCount those runs set and fill the <N> slot — they are not part of the requirement.

Cause 2 —
[mismatch] application-autoscaling__ecs.step-scaling-scale-in-cooldown-suppresses-then-permits (leg 1: exactly one Successful activity was reached after ECS reconciled to the new desiredCount, then the check derives the scale-in cooldown window from its EndTime):
  Expected (AWS): EndTime > StartTime for a fulfilled activity.
  Actual: AssertionError: leg 1: the activity reports EndTime datetime.datetime(2026, 12, 14, 8, 12, 48, 93590, tzinfo=tzlocal()), not after its StartTime datetime.datetime(2026, 12, 14, 8, 12, 48, 93590, tzinfo=tzlocal()); the cooldown window is derived from that EndTime.
  The two timestamps are byte-identical, including microseconds; the literal instant is a per-run clock reading and is not the requirement — the requirement is EndTime strictly after StartTime once the change is fulfilled.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a Fargate ECS cluster and service with a known desiredCount, and RegisterScalableTarget ServiceNamespace=ecs, ScalableDimension=ecs:service:DesiredCount with Min/MaxCapacity bracketing the moves.
3. PutScalingPolicy PolicyType=StepScaling (AdjustmentType=ChangeInCapacity, Cooldown set) and PutMetricAlarm on a high-resolution metric wired to the policy ARN.
4. Publish breaching datapoints until the policy fires; poll ECS until desiredCount reaches the step's value (it does — the movement is correct).
5. Cause 1: call DescribeScalingActivities for the target and list the Descriptions of records with no NotScaledReasons. Observed: both 'Setting desired count to <N>.' and 'Attempting to scale due to alarm triggered'. Expected: only 'Setting desired count to <N>.', with the alarm/policy in Cause and the placeholder reserved for records carrying NotScaledReasons.
6. Cause 2: wait until exactly one activity reports StatusCode='Successful' (ECS has reconciled), then compare its StartTime and EndTime. Observed: identical to the microsecond. Expected: EndTime strictly after StartTime — the cooldown window a client derives is EndTime + the policy's Cooldown, so an EndTime equal to StartTime opens the window too early.
