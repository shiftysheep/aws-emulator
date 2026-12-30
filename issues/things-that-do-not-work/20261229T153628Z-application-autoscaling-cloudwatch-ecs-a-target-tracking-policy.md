Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.metric-math-policy-naming-an-undefined-query-id-rejected-and-no-alarm-made
Issue-Key: application-autoscaling__cloudwatch__ecs.metric-math-policy-naming-an-undefined-query-id-rejected-and-no-alarm-made|_refusal#13|AssertionError|raise AssertionError(f"expected the put to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1884acb5f5d211115ddaf5310e25740ed959633a

# application-autoscaling__cloudwatch__ecs: a target-tracking policy whose expression names an undefined query id is accepted and creates alarms

> _Note: this issue was identified against the code base at commit `1884acb5f5d211115ddaf5310e25740ed959633a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1 — PutScalingPolicy does not relay the alarm service's refusal of a metric-math expression that names a query id no query defines, so the policy is stored and two CloudWatch alarms are created.
AWS: Smithy (com.amazonaws.applicationautoscaling) — PutScalingPolicy models FailedResourceAccessException (httpError 400). A TargetTrackingScaling policy whose CustomizedMetricSpecification.Metrics contains a returned expression referring to an id that is not defined by any query in the list cannot have its alarms created, so AWS refuses the put: HTTP 400, code FailedResourceAccessException, message "Unable to create alarms for scaling policy <policyName> due to reason: Error in expression '<expressionQueryId>': ID '<undefinedId>' not found (Service: AmazonCloudWatch; Status Code: 400; Error Code: ValidationException; Request ID: <request id>; Proxy: null) (Service: AmazonCloudWatch; Status Code: 400; Error Code: ValidationError; Request ID: <request id>; Proxy: null)". Fixed text: "Unable to create alarms for scaling policy ", " due to reason: ", "Error in expression '", "': ID '", "' not found" and the two "(Service: AmazonCloudWatch; Status Code: 400; Error Code: ...; Request ID: ...; Proxy: null)" envelopes; variable parts are the policy name, the two query ids taken from the request, and the per-call request ids. No policy is stored (DescribeScalingPolicies returns an empty list) and NO alarm is created under the target's TargetTracking-<resourceId>- prefix. The same policy whose expression names the defined id is accepted and reports exactly two alarms, both visible in CloudWatch DescribeAlarms.
Emulator: answers HTTP 200 with a PolicyARN and two alarms (TargetTracking-<resourceId>-AlarmHigh-<id> and -AlarmLow-<id>), stores the policy, and leaves those alarms in CloudWatch.
Why: a client relying on the put to reject an unresolvable metric-math expression gets a policy that can never evaluate, plus two alarms AWS never created; cleanup logic that only runs on the refusal path leaks them, and the FailedResourceAccessException branch is never exercised.
Fix: PutScalingPolicy's handler, in the step where it materialises the target-tracking alarms — resolve the metric-math expression against the defined query ids, and on failure create no alarm, write no policy, and raise FailedResourceAccessException with the relayed message above. The same missing relay is filed for the application-autoscaling-only checks in the companion issue covering duplicate query ids, undefined ids and out-of-character-set ids; this check additionally asserts that no alarm is left in CloudWatch.
Traces: application-autoscaling__cloudwatch__ecs.metric-math-policy-naming-an-undefined-query-id-rejected-and-no-alarm-made.

## Evidence
Check application-autoscaling__cloudwatch__ecs.metric-math-policy-naming-an-undefined-query-id-rejected-and-no-alarm-made: PutScalingPolicy(PolicyType=TargetTrackingScaling, Metrics=[{Id:'cpu', MetricStat:…, ReturnData:false}, {Id:'tripled', Expression:'cpuz * 3', ReturnData:true}]) — expected code 'FailedResourceAccessException' with message "Unable to create alarms for scaling policy <name> due to reason: Error in expression 'tripled': ID 'cpuz' not found (Service: AmazonCloudWatch; Status Code: 400; Error Code: ValidationException; Request ID: <id>; Proxy: null) (Service: AmazonCloudWatch; Status Code: 400; Error Code: ValidationError; Request ID: <id>; Proxy: null)", with DescribeScalingPolicies empty and no alarm under prefix 'TargetTracking-service/<cluster>/<service>-'; actual HTTP 200 returning {'PolicyARN': 'arn:aws:autoscaling:<region>:<account>:scalingPolicy:<id>:resource/ecs/service/<cluster>/<service>:policyName/<name>', 'Alarms': [AlarmHigh, AlarmLow]} with both alarms created.

## Steps to Reproduce
1. Create an idle ECS service and register it as an ecs:service:DesiredCount scalable target.
2. Call PutScalingPolicy with PolicyType TargetTrackingScaling and a CustomizedMetricSpecification whose returned query has Expression 'cpuz * 3' while the only defined query id is 'cpu'.
3. Observe HTTP 200 with a PolicyARN and two TargetTracking-* alarms instead of FailedResourceAccessException; DescribeScalingPolicies then lists the policy and CloudWatch DescribeAlarms(AlarmNamePrefix='TargetTracking-service/<cluster>/<service>-') returns the two alarms.
4. Replay check application-autoscaling__cloudwatch__ecs.metric-math-policy-naming-an-undefined-query-id-rejected-and-no-alarm-made to confirm.
