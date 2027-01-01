Issue-Source: trace-sweep-divergence
Issue-Trace: application-autoscaling-policy-type-outside-its-three-values-rejected
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-autoscaling-policy-type-outside-its-three-values-rejected
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: e48420a1aa618158727f2b73030a6087703e6901

# application-autoscaling: PutScalingPolicy policyType enum-validation message emits a stale, unsorted value set

> _Note: this issue was identified against the code base at commit `e48420a1aa618158727f2b73030a6087703e6901`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
One cause: the ValidationException message PutScalingPolicy returns for an out-of-enum PolicyType carries the wrong set of accepted policy types, in the wrong order.

Cause 1 of 1 — the policyType enum value set rendered into the validation message is stale and unsorted (fixture application-autoscaling-policy-type-outside-its-three-values-rejected, step task#6).

AWS: Smithy models PutScalingPolicy.PolicyType as the enum com.amazonaws.applicationautoscaling#PolicyType; the on-disk model carries values [StepScaling, TargetTrackingScaling, PredictiveScaling] (smithy_query shape=PolicyType), but the recorded response shows the live service enumerating FOUR members in lexicographic order. Recorded behavior: HTTP 400, body member `message` = "1 validation error detected: Value '<rejected value>' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: [PredictiveScaling, RightSizing, StepScaling, TargetTrackingScaling]". Fixed text of the template: "1 validation error detected: Value '", "' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: ", and the bracketed value set itself — the set is a property of the service (all four members, lexicographically sorted), not of the request. The only request-derived part is the rejected value between the quotes ('SimpleScaling' in the recording is one such value, not part of the requirement). Hypothesis: the emulator renders the set from the shipped Smithy enum, which predates the RightSizing member and preserves declaration order rather than sorting.

Emulator: returns the correct status (400) and the correct message skeleton but the set "[StepScaling, PredictiveScaling, TargetTrackingScaling]" — RightSizing is missing entirely and the three remaining members are emitted in model-declaration order instead of sorted order.

Why: the bracketed set in this message is how a client (or an operator reading a log) discovers which policy types the service accepts. An emulator that omits RightSizing teaches the client that a value AWS accepts is invalid, and the differing member order breaks any client or test that asserts on the message text for this error class.

Fix: PutScalingPolicy's input validation — specifically the policyType enum-value-set the ValidationException message is rendered from: it must carry all four accepted members including RightSizing and emit them lexicographically sorted, independently of the Smithy enum's declaration order.

Traces: application-autoscaling-policy-type-outside-its-three-values-rejected#task#6 and #task#7 (same cluster, 2 steps).

Related open issue: 20261229T141304Z-application-autoscaling-scaling-policy-responses-omit-modeled-fields.md discusses this same policyType message as its Cause 1, but its registered replay keys cover only the 2xx response-payload paths ($.Alarms[*], $.ScalingPolicies[*].Alarms[*], CustomizedMetricSpecification.Dimensions) — the 400->400 $.message key for PutScalingPolicy is not among them, so this divergence replays as unowned and is filed here with its own key so the fix is gated on it.

## Evidence
Fixture application-autoscaling-policy-type-outside-its-three-values-rejected, step task#6, operation PutScalingPolicy, verdict mismatch.
Expected status 400, actual status 400 (status agrees).
Diverging key $.message:
  expected: "1 validation error detected: Value 'SimpleScaling' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: [PredictiveScaling, RightSizing, StepScaling, TargetTrackingScaling]"
  actual:   "1 validation error detected: Value 'SimpleScaling' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: [StepScaling, PredictiveScaling, TargetTrackingScaling]"
Delta: member RightSizing absent; members not lexicographically sorted. Cluster affects 2 steps: task#6 and task#7.
Model citation: smithy_query shape=PolicyType -> values [StepScaling, TargetTrackingScaling, PredictiveScaling] (three members, declaration order) — the recording proves the live set is four members, sorted.

## Steps to Reproduce
1. Replay fixture application-autoscaling-policy-type-outside-its-three-values-rejected against the emulator.
2. At step task#6, PutScalingPolicy is called with a PolicyType value outside the accepted enum (the recording uses 'SimpleScaling').
3. Inspect the 400 response body's `message` member: the bracketed enum value set reads "[StepScaling, PredictiveScaling, TargetTrackingScaling]" instead of AWS's "[PredictiveScaling, RightSizing, StepScaling, TargetTrackingScaling]".
4. Step task#7 of the same fixture reproduces it identically.
