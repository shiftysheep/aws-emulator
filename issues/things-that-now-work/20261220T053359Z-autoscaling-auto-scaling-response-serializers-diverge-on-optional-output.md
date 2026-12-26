Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-launch-instances-synchronous-into-own-subnet
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-launch-instances-synchronous-into-own-subnet autoscaling-predictive-forecast-for-new-forecast-only-policy
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|LaunchInstances|2xx->2xx|$.LaunchInstancesResponse.LaunchInstancesResult.Instances.member.Origin
Issue-Key: autoscaling|GetPredictiveScalingForecast|2xx->2xx|$.GetPredictiveScalingForecastResponse.GetPredictiveScalingForecastResult.UpdateTime
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: e73b69443ee33af2299847b7b0ae133053058671

# Auto Scaling response serializers diverge on optional output members (LaunchInstances Origin, forecast UpdateTime)

> _Note: this issue was identified against the code base at commit `e73b69443ee33af2299847b7b0ae133053058671`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LaunchInstances

## Description
Two net-new wire divergence clusters where an Auto Scaling 200 response carries the wrong set of optional output members (Cause 1 of 2 and Cause 2 of 2). Both must be re-replayed and closed before this issue is submitted; each names its own fixture and step. Neither cluster was marked OWNED by the replay and neither carries a stub path.

Cause 1 of 2: LaunchInstances omits the Instances[].Origin member.
AWS: recorded behavior only for this member — the checked-in Smithy model (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json) defines LaunchInstances -> Instances: InstanceCollections of InstanceCollection {InstanceType, MarketType, SubnetId, AvailabilityZone, AvailabilityZoneId, InstanceIds} and does not model Origin, so the model says nothing about it. The recording shows AWS serializing an additional Origin member on every instance collection of a successful synchronous LaunchInstances, with the value 'EC2' for a collection launched from EC2 capacity (the same read-back appears on the subsequent step of the fixture). The status (200) and the rest of the collection match.
Emulator: the collection is returned with its other members but Origin is absent entirely ($.LaunchInstancesResponse.LaunchInstancesResult.Instances.member.Origin: missing, expected 'EC2', got None).
Why: a client that branches on where the capacity came from (EC2 capacity vs any other origin) reads no Origin at all, so it cannot classify the launched collection and either treats the field as unsupported or faults on a missing member AWS always sends.
Fix: the LaunchInstances response serializer / the InstanceCollection projection in the autoscaling service — emit Origin for each launched collection, deriving it from the capacity the launch was satisfied from rather than hard-coding a single recording's value.
Traces: autoscaling-launch-instances-synchronous-into-own-subnet#task#6 (cluster also affects #task#7 of the same fixture).

Cause 2 of 2: GetPredictiveScalingForecast emits UpdateTime for a predictive policy that has produced no forecast yet, where AWS omits it.
AWS: Smithy GetPredictiveScalingForecast -> GetPredictiveScalingForecastAnswer {LoadForecast, CapacityForecast, UpdateTime: TimestampType} marks all three required, but the recorded 200 response for a just-created ForecastOnly predictive-scaling policy contains NO UpdateTime member at all (recorded behavior only). Hypothesis: AWS sets UpdateTime only once a forecast has actually been computed for the policy, so a policy with no forecast yet answers without it.
Emulator: the same 200 response but with UpdateTime present, carrying the emulator's current clock value ($...GetPredictiveScalingForecastResult.UpdateTime: unexpected_present, expected None, got a timestamp). The timestamp's value is a per-run clock reading and is not the requirement; the divergence is the member's presence.
Why: UpdateTime's presence is how a client tells 'no forecast has been produced for this policy yet' from 'a forecast exists and was last updated at T'. The emulator always claims a forecast time, so a client that gates on it (or displays 'last updated') reports a forecast immediately after a forecast-only policy is created, when none has been generated.
Fix: the GetPredictiveScalingForecast handler/serializer in the autoscaling service — serialize UpdateTime only when the policy's forecast state has a computed forecast, instead of defaulting it to the current time.
Traces: autoscaling-predictive-forecast-for-new-forecast-only-policy#task#4.

## Evidence
Replay of wire trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health answered 200): 2275/2324 steps passed (97.9%), 15 divergence clusters. Both clusters below carry no owning issue and no stub path.

Cause 1 — fixture autoscaling-launch-instances-synchronous-into-own-subnet, step task#6, operation LaunchInstances, verdict mismatch (expected 200, got 200):
  $.LaunchInstancesResponse.LaunchInstancesResult.Instances.member.Origin: missing (expected 'EC2', got None)
  affected_count 2: also autoscaling-launch-instances-synchronous-into-own-subnet#task#7.

Cause 2 — fixture autoscaling-predictive-forecast-for-new-forecast-only-policy, step task#4, operation GetPredictiveScalingForecast, verdict mismatch (expected 200, got 200):
  $.GetPredictiveScalingForecastResponse.GetPredictiveScalingForecastResult.UpdateTime: unexpected_present (expected None, got '2026-12-20T05:20:25.019Z')
  The timestamp is this run's clock value; the requirement is that the member is absent while the policy has no computed forecast.

Smithy consulted: services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json — LaunchInstances output {AutoScalingGroupName, ClientToken, Instances: InstanceCollections, Errors} with InstanceCollection members InstanceType/MarketType/SubnetId/AvailabilityZone/AvailabilityZoneId/InstanceIds (no Origin modeled); GetPredictiveScalingForecast output {LoadForecast, CapacityForecast, UpdateTime} all required.

## Steps to Reproduce
1. Clone the repo, boot the emulator and replay trace set simparity-wire-aws-v1; the fixtures/steps named under Traces reproduce.
2. Cause 1: create a launch template and an Auto Scaling group over one subnet, then call LaunchInstances with RequestedCapacity=1, a ClientToken and that SubnetId. Expect each Instances member to carry Origin='EC2' alongside InstanceType/SubnetId/InstanceIds; the emulator omits Origin.
3. Cause 2: create a predictive-scaling policy with Mode=ForecastOnly, then call GetPredictiveScalingForecast for it with a StartTime/EndTime window. Expect a 200 whose result has NO UpdateTime member while no forecast has been computed; the emulator returns UpdateTime set to its current clock time.
4. Re-replay autoscaling-launch-instances-synchronous-into-own-subnet#task#6 and autoscaling-predictive-forecast-for-new-forecast-only-policy#task#4 to confirm the fix.
