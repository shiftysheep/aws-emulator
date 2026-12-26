Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged
Issue-Key: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged|run#39|Timeout|w = _wiring()
Issue-Commit: 4102c95dee59db8f4520e7e96d294fa84f1ccdd7

# cloudwatch__ec2__ecs: a managed-scaling capacity provider wires no target-tracking policy and no CapacityProviderReservation alarms, so the targetCapacity>100 rejection scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `4102c95dee59db8f4520e7e96d294fa84f1ccdd7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapacityProvider

## Description
Cause 1 of 1: enabling managed scaling on an EC2_AUTOSCALING capacity provider creates none of the ECS-owned scaling wiring (no target-tracking policy on the Auto Scaling group, hence no AlarmHigh/AlarmLow CloudWatch alarms), so the check's calibration step never observes the pipeline it must watch and the scenario is cut off at the suite's 60 s budget.
AWS: Smithy — ecs CreateCapacityProvider/UpdateCapacityProvider take autoScalingGroupProvider.managedScaling whose status may be ENABLED with a targetCapacity, and UpdateCapacityProvider declares ClientException (client error, HTTP 400). Recorded behavior: with managedScaling ENABLED, ECS itself creates exactly one TargetTrackingScaling policy on the referenced Auto Scaling group, and that policy owns a GreaterThanThreshold 'AlarmHigh' CloudWatch alarm on Namespace 'AWS/ECS/ManagedScaling', MetricName 'CapacityProviderReservation', with dimensions {CapacityProviderName: <capacity provider>, ClusterName: <cluster>}; the policy's TargetValue and that alarm's Threshold both track the capacity provider's targetCapacity, so a valid update (100 -> 80 -> 90) propagates to both, while UpdateCapacityProvider with targetCapacity=101 is refused with ClientException 'The managed scaling target capacity value is invalid. Specify an integer greater than 0 and less than or equal to 100 and try again.' (fixed text; no per-run values) and leaves the provider at its previous targetCapacity with updateStatus UPDATE_COMPLETE.
Emulator: the scenario produces no observable step — the check runs to the 60 s budget and is killed ('Check timed out after 60.0s'). Its first graded read polls autoscaling DescribePolicies for exactly one TargetTrackingScaling policy on the capacity provider's ASG and then CloudWatch DescribeAlarms for that policy's GreaterThanThreshold alarm at threshold 100; neither ever appears, so the out-of-range refusal, the held targetCapacity, the AlarmHigh namespace/metric/dimensions and the post-refusal repair are all ungraded. The same missing-policy root cause is recorded for OTHER check sets by the open issues 20261115T073242Z-cloudformation-ecs-2-net-new-causes-managed-scaling.md and 20261111T064629Z-cloudwatch-ec2-ecs-ecs-managed-scaling-never-creates-the-target-tracking.md; neither carries this check's replay key, so this check needs its own work item.
Why: a managed-scaling capacity provider never scales its ASG and publishes no CapacityProviderReservation alarm, so cluster capacity never grows and every client that inspects the ECS-owned scaling policy or its alarms (to verify a target change landed, or to alarm on reservation) sees nothing at all.
Fix: the ECS CreateCapacityProvider/UpdateCapacityProvider handler — on managedScaling.status ENABLED create (and on update retarget, on disable remove) the ECS-managed target-tracking policy on the referenced Auto Scaling group together with its AWS/ECS/ManagedScaling CapacityProviderReservation alarms dimensioned by CapacityProviderName and ClusterName; and the same handler's validation, which must refuse targetCapacity outside 1-100 with ClientException and the message above while leaving the provider's stored targetCapacity and updateStatus untouched.
Traces: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged.

## Evidence
Expected: after CreateCapacityProvider(managedScaling={status: ENABLED, targetCapacity: 100}) and association with the cluster, autoscaling DescribePolicies on the ASG returns exactly one TargetTrackingScaling policy with TargetValue 100.0 whose named alarms include one GreaterThanThreshold alarm at Threshold 100.0 on ('AWS/ECS/ManagedScaling', 'CapacityProviderReservation') with dimensions {CapacityProviderName: <cp>, ClusterName: <cluster>}; UpdateCapacityProvider(targetCapacity=101) then fails ClientException 'The managed scaling target capacity value is invalid. Specify an integer greater than 0 and less than or equal to 100 and try again.' with the provider still reporting targetCapacity 80 and updateStatus UPDATE_COMPLETE.
Actual: 'Check timed out after 60.0s' — the wiring poll (DescribePolicies + DescribeAlarms) never satisfies, so no policy, no alarm, no refusal code and no refusal message were ever observed.

## Resolution note

The wiring this report names as absent is SERVED by the current code base, and was already
served at the commit this report was written against. Amazon ECS gives a provider over an Auto
Scaling group with managed scaling `ENABLED`, once it reserves capacity for a cluster, exactly
one `TargetTrackingScaling` policy on that group over `AWS/ECS/ManagedScaling`
`CapacityProviderReservation` (dimensions `{CapacityProviderName, ClusterName}`) at the
provider's `targetCapacity`, with the `GreaterThanThreshold` alarm grading that same series
against that same value (`src/state/managed_scaling_policy.rs`,
`src/state/capacity_provider_reservation_series.rs`); an in-range `UpdateCapacityProvider` moves
the provider, the policy and the alarm together and settles `UPDATE_COMPLETE`; and a
`targetCapacity` outside the published 1..100 range is refused with HTTP 400 `ClientException`
and AWS's own sentence, leaving all three where they stood.

Checked over the ASSEMBLED emulator binary, started as a customer starts it and driven with
SigV4-signed HTTPS requests over the same wire protocols an SDK uses (ec2Query, awsQuery,
awsJson), for the whole estate of the recorded scenario — network, instance role and instance
profile, ECS-optimized AMI parameter, launch template, Auto Scaling group (tagged, with metrics
collection on), cluster, provider, association, the hosts the group launched and their
container-instance registrations: every call is answered, the policy and both alarms appear at
once, the scale-out alarm reads `Threshold` 100 over the two documented dimensions, the
reservation series keeps publishing a datapoint a minute for as long as the wiring stands, the
alarm leaves `INSUFFICIENT_DATA` within seconds of the first closed periods, `targetCapacity`
101 is refused with the fixed sentence, and the provider still reports 80 with
`UPDATE_COMPLETE`. No call of the scenario is refused or withheld.

What this change adds is the crate-level suite that pins all of it from the Amazon ECS crate —
`tests/all/managed_scaling_wiring_tracks_its_target.rs`, over one engine carrying Amazon ECS,
Amazon EC2 Auto Scaling, CloudWatch and Amazon EC2 — including the part no suite pinned before:
the AFTERMATH of an out-of-range update. A refused `targetCapacity` leaves the provider's target
capacity, its `updateStatus`, the policy's target value and the alarm's threshold unmoved over a
WINDOW of repeated reads rather than only at the next read, and the wiring it left standing is
still the wiring a later in-range update re-targets (the same alarms, re-targeted rather than
replaced).

The recorded check remains cut off by its own 60 s budget inside its `_wiring()` helper, whose
body the recording does not expose, so the step it waits on beyond the policy, the alarm, the
metric series, the alarm's state, the re-target, the refusal, the held target capacity and the
cluster's attachment is still unknown — the same conclusion the earlier reports of this one
check reached (`20261115T034057Z-cloudwatch-ec2-ecs-the-ecs-managed-scaling-target.md`,
`20261204T205410Z-cloudwatch-ec2-ecs-ecs-managed-scaling-never-wires.md`).

## Steps to Reproduce
1. Replay the behavioral suite and re-run the check in trace_ids.
2. Create an ECS cluster, a launch template and an Auto Scaling group, then ecs CreateCapacityProvider(name=<cp>, autoScalingGroupProvider={autoScalingGroupArn: <asg arn>, managedScaling: {status: ENABLED, targetCapacity: 100}, managedTerminationProtection: DISABLED}) and associate it with the cluster.
3. Call autoscaling DescribePolicies(AutoScalingGroupName=<asg>): exactly one TargetTrackingScaling policy must exist with TargetValue 100.0, and cloudwatch DescribeAlarms on its Alarms must return a GreaterThanThreshold alarm at Threshold 100.0 on AWS/ECS/ManagedScaling / CapacityProviderReservation with dimensions CapacityProviderName and ClusterName.
4. Call ecs UpdateCapacityProvider with managedScaling.targetCapacity=80 (must propagate to policy and alarm), then with 101 (must be refused ClientException with the range message, leaving targetCapacity 80 and updateStatus UPDATE_COMPLETE), then with 90 (must propagate again).
