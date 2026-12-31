Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-abs-on-demand-price-protection-zero-and-negative-refused
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-abs-on-demand-price-protection-zero-and-negative-refused autoscaling-create-group-excluded-instance-types-count autoscaling-create-group-health-check-type-length autoscaling-create-group-hook-spec-metadata-length-bounds create-group-override-image-id-pattern
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.ExcludedInstanceTypes.member[*]
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member
Issue-Key: autoscaling|DescribeLifecycleHooks|2xx->2xx|$.DescribeLifecycleHooksResponse.DescribeLifecycleHooksResult.LifecycleHooks.member.NotificationMetadata
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.ImageId
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: a3b87774667110add7fae6ca594bdb1c27261f32

# autoscaling: DescribeAutoScalingGroups and DescribeLifecycleHooks return fabricated or altered group state (5 causes)

> _Note: this issue was identified against the code base at commit `a3b87774667110add7fae6ca594bdb1c27261f32`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAutoScalingGroups

## Description
Five net-new root causes in the autoscaling read path. They share one fault: what the emulator reads back for a group is not what was created — member values are replaced with placeholders or canned catalogues, and the result set's shape differs from AWS's. All five causes must be closed before this issue is submitted. (The open issue 20261022T112459Z-autoscaling-group-round-trip-create-skips-min-max.md owns a related describe-omits-defaults divergence and already carries its own replay key; the causes below are the ones the replay reports as NOT owned by it.)

Cause 1 of 5: the group's stored OnDemandMaxPricePercentageOverLowestPrice read back is the value AWS refused, not the one AWS stored.
AWS: after the refused zero-valued create and the accepted in-bounds create, DescribeAutoScalingGroups returns MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice as the accepted value ('1' in the recording). Smithy: InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice -> NullablePositiveInteger @range min 0; the >0 rule is recorded behavior only.
Emulator: returns '0' — the value from the create AWS refused.
Why: a client reading its own configuration back sees a price-protection threshold it never successfully set, and any reconcile loop comparing desired vs actual state diverges forever. Hypothesis: this is the state left behind by the group-create validation gap (the zero-valued create was accepted and the later in-bounds create was then refused as a name collision).
Fix: the group's persisted InstanceRequirements in the autoscaling state, written by the CreateAutoScalingGroup handler; the stored value must be the one from the create that was accepted.
Traces: autoscaling-abs-on-demand-price-protection-zero-and-negative-refused#task#8.

Cause 2 of 5: ExcludedInstanceTypes is read back as a canned instance-type catalogue instead of the submitted list.
AWS: DescribeAutoScalingGroups echoes the submitted ExcludedInstanceTypes members, element for element and in order. Smithy: InstanceRequirements.ExcludedInstanceTypes @length 0..400, member ExcludedInstance @length 1..30 @pattern ^[a-zA-Z0-9\.\*\-]+$ — any string matching that member constraint is a legal element, so the submitted elements (the recording submits short tokens such as 'a', 'b', 'c', ...) must come back unchanged.
Emulator: returns an entirely different list — a hard-coded catalogue of real EC2 instance types ('a1.2xlarge', 'a1.4xlarge', 'a1.large', 'a1.medium', 'a1.metal', 'a1.xlarge', 'c1.medium', ...) — so every element index mismatches.
Why: the exclusion list a client configured is unreadable and unverifiable; a client that reads-modifies-writes the list writes back a fabricated catalogue.
Fix: the CreateAutoScalingGroup handler's state write / DescribeAutoScalingGroups serializer for InstanceRequirements.ExcludedInstanceTypes — store and serialize the submitted members instead of substituting a catalogue.
Traces: autoscaling-create-group-excluded-instance-types-count#task#9.

Cause 3 of 5: the DescribeAutoScalingGroups result set differs in cardinality and omits the always-serialized group members.
AWS: for the recorded name filter the result carries exactly one group, serialized with its default-valued members present — Instances, SuspendedProcesses, EnabledMetrics, TrafficSources, Tags, TargetGroupARNs, LoadBalancerNames as empty elements, TerminationPolicies.member=Default, CapacityReservationSpecification.CapacityReservationPreference=default, AvailabilityZoneDistribution.CapacityDistributionStrategy=balanced-best-effort, InstanceLifecyclePolicy.RetentionTriggers.TerminateHookAbandon=terminate, ServiceLinkedRoleARN (the AWSServiceRoleForAutoScaling service-linked role), HealthCheckGracePeriod, NewInstancesProtectedFromScaleIn=false and VPCZoneIdentifier.
Emulator: AutoScalingGroups.member deserializes as a LIST where the recording has a single group object (so the emulator reports more groups than AWS does for the same filter), and the group it returns omits the default-valued members listed above. Hypothesis: the extra member is the group AWS refused to create (over-length HealthCheckType) and the emulator accepted.
Why: a client that selects a group by name gets a different number of groups back, and code that reads the modelled default fields (termination policies, capacity-reservation preference, protection flag, subnets) sees them absent rather than at their AWS defaults.
Fix: the DescribeAutoScalingGroups handler — the name filter's result set and the group serializer's default-valued members.
Traces: autoscaling-create-group-health-check-type-length#task#9.

Cause 4 of 5: DescribeLifecycleHooks does not return the NotificationMetadata that was submitted.
AWS: DescribeLifecycleHooks returns LifecycleHooks.member.NotificationMetadata byte-for-byte as submitted in CreateAutoScalingGroup's LifecycleHookSpecification (the recording submits a ~1023-byte JSON document and reads the identical string back). Smithy: LifecycleHookSpecification.NotificationMetadata -> AnyPrintableAsciiStringMaxLen4000 (@length 1..4000, @pattern ^[\u0009\u000A\u000D\u0020-\u007e]+$); LifecycleHook.NotificationMetadata is the same opaque string.
Emulator: returns a value that diverges from the submitted one — the two begin identically and differ within the body. Hypothesis: the stored string is truncated or re-encoded at the upper length boundary.
Why: the hook payload a client configured is delivered/read back altered, so notification consumers parsing that metadata (JSON in the recording) can receive an incomplete document.
Fix: the lifecycle-hook state written by CreateAutoScalingGroup and the DescribeLifecycleHooks serializer — store and return the metadata string unmodified.
Traces: autoscaling-create-group-hook-spec-metadata-length-bounds#task#7.

Cause 5 of 5: a mixed-instances override's ImageId is read back as a placeholder AMI id.
AWS: DescribeAutoScalingGroups returns MixedInstancesPolicy.LaunchTemplate.Overrides.member.ImageId exactly as submitted. Smithy: LaunchTemplateOverrides.ImageId -> ImageId @length 5..21 @pattern ^ami-[a-z0-9]{1,17}$ — the submitted id is echoed, not regenerated.
Emulator: returns a fixed placeholder 'ami-00000000000000000' instead of the submitted id (the recording submitted 'ami-0000001000c178fd0').
Why: an instance-refresh / ReplaceRootVolume configuration that depends on the override's AMI reads back an AMI that does not exist, and a read-modify-write of the mixed-instances policy would persist the placeholder.
Fix: the CreateAutoScalingGroup handler's persistence of LaunchTemplateOverrides.ImageId and/or the DescribeAutoScalingGroups serializer for that member — echo the submitted id.
Traces: create-group-override-image-id-pattern#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (246 fixtures, 2727 steps, 62 mismatched, score 97.7%). All five clusters carry empty stub_path and empty owned_by.

Cause 1 — autoscaling-abs-on-demand-price-protection-zero-and-negative-refused#task#8, DescribeAutoScalingGroups, expected 200 / actual 200:
  $.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice: value_mismatch (expected '1', got '0')

Cause 2 — autoscaling-create-group-excluded-instance-types-count#task#9, DescribeAutoScalingGroups, expected 200 / actual 200:
  ...InstanceRequirements.ExcludedInstanceTypes.member[0]: missing (expected 'a', got 'a1.2xlarge')
  ...ExcludedInstanceTypes.member[1]: missing (expected 'b', got 'a1.4xlarge')
  ...ExcludedInstanceTypes.member[2]: missing (expected 'c', got 'a1.large')
  ...ExcludedInstanceTypes.member[3]: missing (expected 'd', got 'a1.medium')
  ...ExcludedInstanceTypes.member[4]: missing (expected 'e', got 'a1.metal')
  ... (every element of the submitted list mismatches; the emulator's list is a catalogue of real instance types)

Cause 3 — autoscaling-create-group-health-check-type-length#task#9, DescribeAutoScalingGroups, expected 200 / actual 200:
  $.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member: type_mismatch
  expected a single group object containing {HealthCheckType, Instances:'', CapacityReservationSpecification:{CapacityReservationPreference:'default'}, TerminationPolicies:{member:'Default'}, DefaultCooldown:'300', EnabledMetrics:'', AvailabilityZones:{member:'us-west-2a'}, TargetGroupARNs:'', AvailabilityZoneIds:{member:'usw2-az2'}, HealthCheckGracePeriod:'0', NewInstancesProtectedFromScaleIn:'false', TrafficSources:'', LoadBalancerNames:'', InstanceLifecyclePolicy:{RetentionTriggers:{TerminateHookAbandon:'terminate'}}, ServiceLinkedRoleARN:..., AvailabilityZoneDistribution:{CapacityDistributionStrategy:'balanced-best-effort'}, Tags:'', SuspendedProcesses:'', VPCZoneIdentifier:...}
  actual   a LIST of group objects whose first element carries only {AutoScalingGroupName, AutoScalingGroupARN, LaunchTemplate, MinSize, MaxSize, DesiredCapacity, DefaultCooldown, AvailabilityZones, AvailabilityZoneIds, LoadBala...}

Cause 4 — autoscaling-create-group-hook-spec-metadata-length-bounds#task#7, DescribeLifecycleHooks, expected 200 / actual 200:
  $.DescribeLifecycleHooksResponse.DescribeLifecycleHooksResult.LifecycleHooks.member.NotificationMetadata: value_mismatch — expected the submitted '{"purpose":"drain","note":"payload~0123456789 ... payload}' string, got a value that diverges from it inside the body.

Cause 5 — create-group-override-image-id-pattern#task#8, DescribeAutoScalingGroups, expected 200 / actual 200:
  ...MixedInstancesPolicy.LaunchTemplate.Overrides.member.ImageId: value_mismatch (expected 'ami-0000001000c178fd0', got 'ami-00000000000000000')

Model evidence (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json): InstanceRequirements.ExcludedInstanceTypes @length 0..400 / member ExcludedInstance @length 1..30 @pattern ^[a-zA-Z0-9\.\*\-]+$; InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice -> NullablePositiveInteger @range min 0; LaunchTemplateOverrides.ImageId -> ImageId @length 5..21 @pattern ^ami-[a-z0-9]{1,17}$; LifecycleHookSpecification.NotificationMetadata -> AnyPrintableAsciiStringMaxLen4000 @length 1..4000 @pattern ^[\u0009\u000A\u000D\u0020-\u007e]+$.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at the autoscaling DescribeAutoScalingGroups / DescribeLifecycleHooks clusters.
3. Cause 1: replay autoscaling-abs-on-demand-price-protection-zero-and-negative-refused through step task#8 and read InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice off the described group.
4. Cause 2: replay autoscaling-create-group-excluded-instance-types-count through step task#9 — create a group whose override InstanceRequirements.ExcludedInstanceTypes holds the submitted token list, then DescribeAutoScalingGroups and compare the list element for element.
5. Cause 3: replay autoscaling-create-group-health-check-type-length through step task#9 — DescribeAutoScalingGroups with the recorded name filter; compare the number of groups returned and the presence of the default-valued members.
6. Cause 4: replay autoscaling-create-group-hook-spec-metadata-length-bounds through step task#7 — CreateAutoScalingGroup with a LifecycleHookSpecification carrying the ~1023-byte NotificationMetadata, then DescribeLifecycleHooks and diff the returned string against the submitted one.
7. Cause 5: replay create-group-override-image-id-pattern through step task#8 — DescribeAutoScalingGroups and read Overrides.member.ImageId.
