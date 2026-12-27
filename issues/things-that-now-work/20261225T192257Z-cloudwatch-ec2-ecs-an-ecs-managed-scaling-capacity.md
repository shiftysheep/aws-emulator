Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged
Issue-Key: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged|run#39|Timeout|w = _wiring()
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1631f22504b6571ae0f5d747e4d5fd3e7f772814

# cloudwatch__ec2__ecs: an ECS managed-scaling capacity provider never produces the ECS-managed ASG target-tracking policy or its AWS/ECS/ManagedScaling CapacityProviderReservation alarm, so the targetCapacity range-refusal differential reaches no verdict

> _Note: this issue was identified against the code base at commit `1631f22504b6571ae0f5d747e4d5fd3e7f772814`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCapacityProvider

## Description
One root cause, grounded in the single failing behavioral check the suite lists under '### cloudwatch__ec2__ecs' and marks neither ALREADY FILED nor OWNED (a timed-out check carries no replay key, so the ownership index could not bind it). Failing check id: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged.

Cause 1 of 1: an Auto Scaling group capacity provider created with autoScalingGroupProvider.managedScaling {status: ENABLED, targetCapacity: N} and associated with a cluster via PutClusterCapacityProviders produces no ECS-managed scaling wiring at all — no TargetTrackingScaling policy on the named Auto Scaling group, hence no alarm names to read back, hence no CloudWatch AlarmHigh — so the whole scenario (valid update 100 -> 80 propagates, targetCapacity=101 is refused and the wiring is held at 80, valid update to 90 propagates again) is never graded. Failing check id for this cause: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged.

AWS:      ECS Smithy model, ManagedScaling.targetCapacity -> ManagedScalingTargetCapacity @range min 1 max 100, documented as 'The target capacity utilization as a percentage for the capacity provider. The specified value must be greater than 0 and less than or equal to 100'; the ManagedScaling structure's own documentation states 'When managed scaling is turned on, Amazon ECS manages the scale-in and scale-out actions of the Auto Scaling group. Amazon ECS manages a target tracking scaling policy using an Amazon ECS managed CloudWatch metric with the specified targetCapacity value as the target value for the metric.' UpdateCapacityProvider (input name @required, cluster, autoScalingGroupProvider: AutoScalingGroupProviderUpdate) models ClientException / InvalidParameterException / ClusterNotFoundException / UnsupportedFeatureException / AccessDeniedException at 400-403 and ServerException at 500. Recorded behavior for the sequencing: after CreateCapacityProvider + PutClusterCapacityProviders, describe_policies on the provider's Auto Scaling group answers with exactly one PolicyType 'TargetTrackingScaling' policy whose TargetTrackingConfiguration.TargetValue equals the provider's targetCapacity, whose Alarms list names CloudWatch alarms, and whose GreaterThanThreshold alarm (AlarmHigh) has Namespace 'AWS/ECS/ManagedScaling', MetricName 'CapacityProviderReservation', Threshold equal to that same targetCapacity, and Dimensions exactly {CapacityProviderName: <provider name>, ClusterName: <cluster name>}. A valid UpdateCapacityProvider(targetCapacity=80) settles the provider at updateStatus 'UPDATE_COMPLETE' and the cluster at attachmentsStatus 'UPDATE_COMPLETE', and the new value reaches both the policy TargetValue and the AlarmHigh Threshold. An out-of-range UpdateCapacityProvider(targetCapacity=101) is refused with HTTP 400, error code 'ClientException' and the message 'The managed scaling target capacity value is invalid. Specify an integer greater than 0 and less than or equal to 100 and try again.' — that whole sentence is fixed text, it carries no values from the request — after which DescribeCapacityProviders still reports targetCapacity 80 and updateStatus 'UPDATE_COMPLETE' and the policy/AlarmHigh keep reading 80. Provider name, cluster name, Auto Scaling group name and alarm names are values from the request and the emulator's state; the requirement is that each of those states exists and is readable.

Emulator: nothing observable at any step. The replay verdict is only 'Error: Check timed out after 60.0s'; no assertion in the check was ever reached, so the emulator produced neither a target-tracking policy, nor an alarm, nor a provider update result, nor the out-of-range refusal. Every wait inside the check is itself a bounded poll with its own failure message (the ECS-wiring poll, the propagation polls and the attachments/update-status settle polls are each 300 s), so each would have reported 'did not happen within 300s; last read ...' had it been the thing that ran out; instead the process was killed at the harness cap while the FIRST poll — 'ECS wiring <provider> into a target-tracking policy at 100' — was still waiting for state the emulator never reaches. Hypothesis: ECS never creates the managed scaling target-tracking policy (and its two CloudWatch alarms) on the associated Auto Scaling group, so describe_policies answers with no TargetTrackingScaling policy and the probe can never return a reading. A related open issue reports that UpdateCapacityProvider itself answers 501 NotImplemented (20261108T150857Z-ecs-2-net-new-causes-updatecapacityprovider-is-a.md); that issue is filed under the 'ecs' service token and covers the operation stub, not the absent managed-scaling-to-CloudWatch wiring this check is blocked on, and the check here never gets as far as calling it.

Why:      a client that turns managed scaling on has no way to see that ECS took over scaling of its Auto Scaling group: the policy it is told to expect is absent, the AWS/ECS/ManagedScaling CapacityProviderReservation alarm it would graph or alarm on never exists, and a hang is indistinguishable from an unsupported feature. Because the wiring is absent, the modelled 1-100 range on targetCapacity is also unverifiable: an out-of-range value is never seen to be withheld, so a client can neither rely on the refusal nor on the previous target being held, and a wrongly-accepted 101 would silently corrupt the scaling target.

Fix:      the ECS crate's capacity-provider state and its managed-scaling reconciliation — CreateCapacityProvider / PutClusterCapacityProviders must, for a provider with managedScaling.status ENABLED, materialise an ECS-owned TargetTrackingScaling policy on the provider's Auto Scaling group plus its CloudWatch AlarmHigh/AlarmLow on namespace AWS/ECS/ManagedScaling, metric CapacityProviderReservation, dimensioned by CapacityProviderName and ClusterName, with TargetValue/Threshold tracking targetCapacity; UpdateCapacityProvider's validation must enforce the modelled 1-100 range with the ClientException message above and leave the provider, its updateStatus and the downstream policy/alarm untouched on refusal, and must drive the cluster attachment back to UPDATE_COMPLETE on success.

Traces:   cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged.

## Evidence
Failing check cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged — verdict [mismatch], detail verbatim: 'Error: Check timed out after 60.0s'. No assertion was reached, so the emulator produced no status code, error code or message for any step of the scenario.

Expected (AWS), in order:
  1. After CreateCapacityProvider(managedScaling {status ENABLED, targetCapacity 100}, managedTerminationProtection DISABLED) over an ASG and PutClusterCapacityProviders associating it with the cluster, autoscaling.DescribePolicies(AutoScalingGroupName=<asg>) answers with exactly one PolicyType 'TargetTrackingScaling' policy, TargetTrackingConfiguration.TargetValue == 100.0, and a non-empty Alarms list.
  2. cloudwatch.DescribeAlarms(AlarmNames=<those alarms>) answers with exactly one GreaterThanThreshold alarm; its Threshold == 100.0, (Namespace, MetricName) == ('AWS/ECS/ManagedScaling', 'CapacityProviderReservation'), Dimensions == {CapacityProviderName: <provider>, ClusterName: <cluster>}.
  3. UpdateCapacityProvider(name=<provider>, autoScalingGroupProvider={managedScaling:{status ENABLED, targetCapacity 80}}) succeeds; the policy TargetValue and the AlarmHigh Threshold both reach 80.0 with unchanged dimensions; DescribeCapacityProviders reports targetCapacity 80 and updateStatus 'UPDATE_COMPLETE'; DescribeClusters(include=['ATTACHMENTS']) reports attachmentsStatus 'UPDATE_COMPLETE'.
  4. UpdateCapacityProvider(... targetCapacity 101) is refused: HTTP 400, Error.Code 'ClientException', Error.Message exactly 'The managed scaling target capacity value is invalid. Specify an integer greater than 0 and less than or equal to 100 and try again.' (fixed text in full; no request values are interpolated).
  5. After that refusal DescribeCapacityProviders still reports targetCapacity 80 with updateStatus 'UPDATE_COMPLETE', and repeated reads of the policy/AlarmHigh over a >=60 s watch window all read (80.0, 80.0).
  6. A following UpdateCapacityProvider(... targetCapacity 90) again propagates to the policy and the AlarmHigh and settles UPDATE_COMPLETE.

Actual (emulator): none of the above was observed — the process was killed at the harness cap with no assertion result, while the step-1 poll (bounded at 300 s with its own 'did not happen within 300s' message) was still waiting, which places the stall at the ECS-managed target-tracking policy/alarm never being created rather than at any later propagation or refusal step.

## Resolution note

Cause 1 — "an Auto Scaling group capacity provider created with managedScaling ENABLED and
associated with a cluster produces no ECS-managed scaling wiring at all" — is DECLINED: it is not
a defect of this code base. The wiring the report names as absent is served, and was served at the
commit the report was written against. A provider over a caller's Auto Scaling group with managed
scaling `ENABLED` that reserves capacity for a cluster has exactly one Amazon ECS-owned
`TargetTrackingScaling` policy on that group, over the `AWS/ECS/ManagedScaling`
`CapacityProviderReservation` series of that `(provider, cluster)` pair (dimensions
`{CapacityProviderName, ClusterName}`), at the provider's own `targetCapacity`, with the
`GreaterThanThreshold` alarm grading that same series against that same value
(`src/state/managed_scaling_policy.rs`, `src/state/capacity_provider_reservation_series.rs`, and
the alarms Amazon EC2 Auto Scaling's own writer materialises in CloudWatch); the cluster reports
the plan as its own attachment and settles `attachmentsStatus` `UPDATE_COMPLETE`
(`src/state/cluster_attachments.rs`); an in-range `UpdateCapacityProvider` moves provider, policy
and alarm together and settles `UPDATE_COMPLETE`; and a `targetCapacity` outside the published
1..100 range is refused with HTTP 400 `ClientException` and AWS's fixed sentence, leaving all
three where they stood (`src/ops/update_capacity_provider.rs`,
`crate::state::managed_scaling_target_capacity_violation`).

What this change adds is the suite that pins the rule over the ESTATE this report records, which no
suite spanned before: `tests/all/managed_scaling_wiring_on_a_group_that_launches_nothing.rs` builds
a VPC and a private subnet through Amazon EC2's own API, a launch template through it, an Auto
Scaling group placed in that subnet at zero capacity whose scaling processes are SUSPENDED through
Amazon EC2 Auto Scaling's own API — a group that holds no host and can never acquire one — binds a
provider onto it by the ARN that service minted as well as by the group's short name, and then
drives the whole recorded sequence: the wiring appears and tracks the created target, the cluster
attaches the plan `DescribePolicies` reports, an in-range update moves all of it, each value
outside the range is refused with the fixed sentence and moves none of it over a window of repeated
reads, and a later in-range update re-targets the same plan and the same alarms.

The recorded check is still cut off by its own 60 s replay budget inside its `_wiring()` helper,
whose body the recording does not expose — the same conclusion the earlier reports of this one
check reached (`20261115T034057Z-…`, `20261120T071621Z-…`, `20261204T205410Z-…`,
`20261208T131502Z-…`). Its own step 5 watches the refused wiring over a `>=60 s` window, so the
check's wall clock exceeds that budget whatever the emulator answers. No call of the scenario is
refused or withheld.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Create a VPC and a private subnet, an ECS-optimized launch template (ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id')) and an Auto Scaling group over that subnet with capacity 0 and the Launch process suspended.
3. ecs.CreateCluster(clusterName=<cluster>).
4. ecs.CreateCapacityProvider(name=<provider>, autoScalingGroupProvider={autoScalingGroupArn: <asg arn>, managedScaling: {status: 'ENABLED', targetCapacity: 100}, managedTerminationProtection: 'DISABLED'}) and ecs.PutClusterCapacityProviders associating it with the cluster.
5. Poll autoscaling.DescribePolicies(AutoScalingGroupName=<asg>) for a single TargetTrackingScaling policy with TargetValue 100 and a non-empty Alarms list, then cloudwatch.DescribeAlarms for its GreaterThanThreshold alarm — expect Threshold 100, Namespace 'AWS/ECS/ManagedScaling', MetricName 'CapacityProviderReservation', Dimensions {CapacityProviderName, ClusterName}. Observe that no such policy or alarm ever appears.
6. ecs.UpdateCapacityProvider(name=<provider>, autoScalingGroupProvider={managedScaling: {status: 'ENABLED', targetCapacity: 80}}) and re-read the policy/alarm and ecs.DescribeCapacityProviders — expect 80 everywhere and updateStatus 'UPDATE_COMPLETE'.
7. ecs.UpdateCapacityProvider(... targetCapacity=101) — expect HTTP 400 ClientException with the message quoted in the evidence, then re-read and expect the provider, the policy and the AlarmHigh all still at 80.
8. ecs.UpdateCapacityProvider(... targetCapacity=90) — expect it to propagate again.
9. Re-replay the check id in trace_ids.
