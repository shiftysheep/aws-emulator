Issue-Source: trace-sweep-divergence
Issue-Trace: aas-target-tracking-metric-query-id-character-range
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aas-target-tracking-metric-query-id-character-range applicationautoscaling-target-tracking-query-metric-namespace-character-range application-autoscaling-predictive-custom-metric-query-control-characters application-autoscaling-predictive-metric-math-expression-character-grammar application-autoscaling-target-tracking-metric-query-name-and-stat-character-grammar applicationautoscaling-target-tracking-metric-math-expression-character-grammar application-autoscaling-predictive-scaling-metric-type-length-bounds
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->4xx|$.__type
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->4xx|$.message
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|$.__type
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|$.message
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|status
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|$.Message
Issue-Key: application-autoscaling|DescribeScalingPolicies|2xx->2xx|$.ScalingPolicies[*]
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# application-autoscaling: PutScalingPolicy skips metric-query grammar and predefined-metric-type validation

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Four causes, all rooted in PutScalingPolicy performing no constraint validation on the metric-query members of its policy configurations and no semantic validation of the predefined metric type, so malformed policies are accepted (or rejected with the wrong error) and then persisted.

Cause 1 of 4 — metric-query Id regex is not validated, and target existence is checked first (fixture aas-target-tracking-metric-query-id-character-range, step task#1).
AWS: Smithy (com.amazonaws.applicationautoscaling) — PutScalingPolicy.TargetTrackingScalingPolicyConfiguration.CustomizedMetricSpecification.Metrics is a list of TargetTrackingMetricDataQuery whose required member Id carries @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$ (and @length 1..255); the modeled errors include ValidationException and ObjectNotFoundException, both httpError 400. Protocol-level constraint validation runs BEFORE the scalable-target lookup, so a request whose metric-query Id contains a character outside that pattern is rejected with HTTP 400, __type ValidationException and message "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the pattern itself; the only variable part is the member path, taken from the request (here targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.id).
Emulator: returns HTTP 400 but with __type 'ObjectNotFoundException' and message 'No scalable target registered for service namespace: <ns>, resource ID: <resourceId>, scalable dimension: <dimension>' — i.e. it never applies the @pattern constraint and falls through to the registration check.
Why: a client that catches ValidationException to surface a malformed metric query instead sees ObjectNotFoundException and concludes its scalable target is missing; retry/registration logic fires on a request that is simply malformed, and the real defect (the bad Id) is never reported.
Fix: PutScalingPolicy's request validation — apply the modeled @pattern/@length constraints over the whole input closure (including nested metric-query lists) and emit ValidationException before the handler resolves the scalable target.
Traces: aas-target-tracking-metric-query-id-character-range#task#1; applicationautoscaling-target-tracking-query-metric-namespace-character-range#task#1.

Cause 2 of 4 — control characters in metric-query Label/Id/Expression are accepted with HTTP 200 (fixture application-autoscaling-predictive-custom-metric-query-control-characters, step task#7).
AWS: Smithy — PredictiveScalingMetricDataQuery.Label and TargetTrackingMetricDataQuery.Label target XmlString with @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; Id and Expression carry the same pattern. A control character (e.g. U+0003) in any of them fails the pattern, so AWS answers HTTP 400, __type ValidationException, message "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*" — same template as Cause 1, with the member path taken from the request.
Emulator: answers HTTP 200 with a normal PutScalingPolicyResponse; no __type and no message at all.
Why: the client's invalid policy appears to have been created. Nothing surfaces the rejected character, and downstream code builds on a policy that AWS would never have stored, so the emulator and AWS diverge permanently from this point on.
Fix: PutScalingPolicy's request validation — the same closure-wide @pattern enforcement over predictive and target-tracking metric-query members (Id, Label, Expression, metric name/namespace).
Traces: application-autoscaling-predictive-custom-metric-query-control-characters#task#7 and #task#8; application-autoscaling-predictive-metric-math-expression-character-grammar#task#6; application-autoscaling-target-tracking-metric-query-name-and-stat-character-grammar#task#6 and #task#7; applicationautoscaling-target-tracking-metric-math-expression-character-grammar#task#6.

Cause 3 of 4 — a predefined scaling metric type that is not supported for the scalable dimension is accepted (fixture application-autoscaling-predictive-scaling-metric-type-length-bounds, step task#8).
AWS: recorded behavior only for the pairing rule (the model types PredefinedMetricType as an enum — MetricType / PredictiveScalingMetricType — but does not model which values pair with which scalable dimension). The recording shows AWS answering HTTP 400, __type ValidationException, message "The predefined scaling metric type for scalable dimension <scalableDimension> isn't valid. The supported values are: <list>." Fixed text: "The predefined scaling metric type for scalable dimension ", " isn't valid. The supported values are: " and the trailing period; variable parts are the scalable dimension from the request and the supported-metric list for that dimension (for ecs:service:DesiredCount the recording shows ECSServiceAverageMemoryUtilization, ALBRequestCountPerTarget and ECSServiceAverageCPUUtilization, the last two joined by " and ").
Emulator: answers HTTP 200 and creates the policy; no __type, no Message.
Why: a client that mistypes or mis-pairs a predefined metric type gets a policy that silently cannot scale, instead of the explicit 400 that tells it which metric types the dimension supports.
Fix: PutScalingPolicy's validation — a dimension-to-predefined-metric-type table consulted for both predictive and target-tracking predefined metric specifications, raising ValidationException with the message above.
Traces: application-autoscaling-predictive-scaling-metric-type-length-bounds#task#8.

Cause 4 of 4 — the wrongly-accepted policy is persisted and returned by DescribeScalingPolicies (fixture application-autoscaling-predictive-custom-metric-query-control-characters, step task#9).
AWS: because the PutScalingPolicy in Cause 2 is rejected, the subsequent DescribeScalingPolicies returns no policy for that name — ScalingPolicies is empty for that entry.
Emulator: DescribeScalingPolicies returns HTTP 200 with an extra ScalingPolicies[0] describing the policy that should never have existed, echoing the control character back inside the metric-query Id.
Why: the client sees a policy AWS does not have; any list-then-act logic (delete, update, count against the per-target policy limit) operates on a phantom policy, and the control character leaks into responses the client parses.
Fix: the same validation gate in PutScalingPolicy — once the request is rejected, nothing is written to the policy state, so this clears with Cause 2; no separate change in DescribeScalingPolicies' handler is needed beyond confirming it reads only committed state.
Traces: application-autoscaling-predictive-custom-metric-query-control-characters#task#9; application-autoscaling-predictive-metric-math-expression-character-grammar#task#7; application-autoscaling-predictive-scaling-metric-type-length-bounds#task#9; application-autoscaling-target-tracking-metric-query-name-and-stat-character-grammar#task#8; applicationautoscaling-target-tracking-metric-math-expression-character-grammar#task#7.

Not covered by the open issue 20261228T213237Z-application-autoscaling-scalabledimension-enum-validation-message-emits-the.md: that one is about the member ORDER of the scalableDimension enum set inside an already-emitted ValidationException message, whereas these four causes are about validation that never runs at all.

## Evidence
Cause 1 (aas-target-tracking-metric-query-id-character-range#task#1, PutScalingPolicy): expected status 400 with $.__type = 'ValidationException' and $.message = "1 validation error detected: Value at 'targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.id' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*"; actual status 400 with $.__type = 'ObjectNotFoundException' and $.message = 'No scalable target registered for service namespace: ecs, resource ID: service/<cluster>/<service>, scalable dimension: ecs:service:DesiredCount'.

Cause 2 (application-autoscaling-predictive-custom-metric-query-control-characters#task#7, PutScalingPolicy): expected status 400, $.__type 'ValidationException', $.message "1 validation error detected: Value at 'predictiveScalingPolicyConfiguration.metricSpecifications.1.member.customizedLoadMetricSpecification.metricDataQueries.1.member.label' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*"; actual status 200 with both fields absent. 6 steps in the cluster.

Cause 3 (application-autoscaling-predictive-scaling-metric-type-length-bounds#task#8, PutScalingPolicy): expected status 400, $.__type 'ValidationException', $.Message "The predefined scaling metric type for scalable dimension ecs:service:DesiredCount isn't valid. The supported values are: ECSServiceAverageMemoryUtilization, ALBRequestCountPerTarget and ECSServiceAverageCPUUtilization."; actual status 200 with both fields absent.

Cause 4 (application-autoscaling-predictive-custom-metric-query-control-characters#task#9, DescribeScalingPolicies): expected no ScalingPolicies entry; actual status 200 with $.ScalingPolicies[0] present (PolicyType PredictiveScaling, CustomizedCapacityMetricSpecification.MetricDataQueries[0].Id containing a raw U+0003 control character). 5 steps in the cluster.

## Steps to Reproduce
1. Replay fixture aas-target-tracking-metric-query-id-character-range and compare step task#1 (PutScalingPolicy with a metric-query Id containing a character outside the modeled pattern): the emulator answers ObjectNotFoundException instead of ValidationException.
2. Replay application-autoscaling-predictive-custom-metric-query-control-characters: step task#7 (PutScalingPolicy with a control character in a predictive metric-query Label) returns 200 instead of 400/ValidationException, and step task#9 (DescribeScalingPolicies) then lists the policy that should not exist.
3. Replay application-autoscaling-predictive-scaling-metric-type-length-bounds step task#8 (PutScalingPolicy with a predefined scaling metric type unsupported for ecs:service:DesiredCount): the emulator returns 200 instead of 400 with the "predefined scaling metric type ... isn't valid" ValidationException.
