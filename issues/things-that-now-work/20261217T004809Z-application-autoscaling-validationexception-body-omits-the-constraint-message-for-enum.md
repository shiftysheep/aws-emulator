Issue-Source: trace-sweep-divergence
Issue-Trace: aas-forecast-request-enum-edges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aas-forecast-request-enum-edges aas-forecast-request-length-edges aas-forecast-request-pattern-edges application-autoscaling-delete-scaling-policy-enum-member-rejections application-autoscaling-delete-scaling-policy-name-and-resource-length-edges application-autoscaling-delete-scaling-policy-namespace-and-dimension-enum-edges application-autoscaling-delete-scheduled-action-enum-edge application-autoscaling-delete-scheduled-action-length-edge application-autoscaling-describe-scheduled-actions-enum-edge application-autoscaling-describe-targets-namespace-and-dimension-outside-enum applicationautoscaling-scaling-policy-listing-enum-edges applicationautoscaling-scheduled-action-namespace-and-dimension-enum-edges applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges describe-scaling-activities-enum-edges describe-scaling-activities-resource-id-length-edge aas-deregister-target-resource-id-length-edge application-autoscaling-deregister-target-namespace-and-dimension-outside-enum applicationautoscaling-scaling-policy-name-and-resource-id-length-edges
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|GetPredictiveScalingForecast|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DeleteScalingPolicy|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DeleteScheduledAction|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DescribeScheduledActions|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DescribeScalableTargets|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DescribeScalingPolicies|4xx->4xx|$.Message
Issue-Key: application-autoscaling|PutScheduledAction|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DescribeScalingActivities|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DeregisterScalableTarget|4xx->4xx|$.Message
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# ValidationException body omits the constraint Message for enum and length rejections

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPredictiveScalingForecast

## Description
Ten net-new causes, all one shared fault: Application Auto Scaling rejects a request whose member violates a modelled enum or @length constraint with HTTP 400 / __type ValidationException whose body carries the AWS framework constraint message, and the emulator answers 400 with a ValidationException that carries NO message member at all. The replay reports every one of these as `$.Message: missing (... got None)` — the status and the error code are right, only the message is absent.

The required message is one fixed template. For an enum member: "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy enum value set: [<the enum's values>]". For a length member: "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". Fixed text is everything outside the angle brackets; the variable parts are the rejected value and the member name taken from the request, and the enum value set / limit taken from the model. Never the literal probe names or generated ids in the recordings below — those merely fill the template.

Cause 1 of 10: GetPredictiveScalingForecast, ServiceNamespace outside the enum. AWS: Smithy ServiceNamespace is an enum with values [ecs, elasticmapreduce, ec2, appstream, dynamodb, rds, sagemaker, custom-resource, comprehend, lambda, cassandra, kafka, elasticache, neptune, workspaces]; the op models ValidationException (httpError 400, member Message). Recording: 400, Message = "1 validation error detected: Value 'ecs-service' at 'serviceNamespace' failed to satisfy constraint: Member must satisfy enum value set: [comprehend, rds, sagemaker, appstream, elasticmapreduce, dynamodb, lambda, ecs, cassandra, ec2, neptune, kafka, workspaces, custom-resource, elasticache]". Emulator: 400 with no Message member. Why: a client that surfaces or parses the validation message to tell the user which member was wrong gets an empty error. Fix: the shared request-validation layer that builds the ValidationException body for GetPredictiveScalingForecast. Traces: aas-forecast-request-enum-edges#task#1 (cluster of 9 steps, also covering aas-forecast-request-length-edges and aas-forecast-request-pattern-edges).

Cause 2 of 10: DeleteScalingPolicy, ServiceNamespace outside the enum. AWS: Smithy DeleteScalingPolicy.ServiceNamespace -> ServiceNamespace enum, required; errors include ValidationException. Recording: 400, Message = the enum template above with value 'dynamo-db' at 'serviceNamespace'. Emulator: 400 with no Message. Why: same. Fix: DeleteScalingPolicy's input validation. Traces: application-autoscaling-delete-scaling-policy-enum-member-rejections#task#2 (cluster of 6, also delete-scaling-policy-name-and-resource-length-edges, delete-scaling-policy-namespace-and-dimension-enum-edges).

Cause 3 of 10: DeleteScheduledAction, ServiceNamespace outside the enum. AWS: same enum shape; recording 400 with the enum template, value 'custom-resources' at 'serviceNamespace'. Emulator: 400, no Message. Fix: DeleteScheduledAction's input validation. Traces: application-autoscaling-delete-scheduled-action-enum-edge#task#2 (cluster of 3).

Cause 4 of 10: DescribeScheduledActions, ServiceNamespace outside the enum. AWS: Smithy DescribeScheduledActions.ServiceNamespace -> ServiceNamespace enum, required; ValidationException modelled. Recording: 400 with the enum template, value 'custom-resources'. Emulator: 400, no Message. Fix: DescribeScheduledActions' input validation. Traces: application-autoscaling-describe-scheduled-actions-enum-edge#task#2 (cluster of 2).

Cause 5 of 10: DescribeScalableTargets, ServiceNamespace outside the enum. AWS: recording 400 with the enum template, value 'dynamo'. Emulator: 400, no Message. Fix: DescribeScalableTargets' input validation. Traces: application-autoscaling-describe-targets-namespace-and-dimension-outside-enum#task#1 (cluster of 2).

Cause 6 of 10: DescribeScalingPolicies, ServiceNamespace outside the enum. AWS: Smithy DescribeScalingPolicies.ServiceNamespace required enum; ValidationException modelled. Recording: 400 with the enum template, value 'dynamo-db'. Emulator: 400, no Message. Fix: DescribeScalingPolicies' input validation. Traces: applicationautoscaling-scaling-policy-listing-enum-edges#task#1 (cluster of 2).

Cause 7 of 10: PutScheduledAction, ServiceNamespace outside the enum (enum is case-sensitive, so 'DynamoDB' is not 'dynamodb'). Recording: 400 with the enum template, value 'DynamoDB'. Emulator: 400, no Message. Fix: PutScheduledAction's input validation. Traces: applicationautoscaling-scheduled-action-namespace-and-dimension-enum-edges#task#4 (cluster of 5, also scheduled-action-schedule-and-timezone-length-edges).

Cause 8 of 10: DescribeScalingActivities, ServiceNamespace outside the enum. Recording: 400 with the enum template, value 'DynamoDB'. Emulator: 400, no Message. Fix: DescribeScalingActivities' input validation. Traces: describe-scaling-activities-enum-edges#task#1 (cluster of 3, also describe-scaling-activities-resource-id-length-edge).

Cause 9 of 10: DeregisterScalableTarget, ResourceId longer than its maximum. AWS: Smithy DeregisterScalableTarget.ResourceId -> ResourceIdMaxLen1600, @length min 1 max 1600. Recording: 400, Message = "1 validation error detected: Value '<the oversized resourceId>' at 'resourceId' failed to satisfy constraint: Member must have length less than or equal to 1600". Emulator: 400, no Message. Fix: DeregisterScalableTarget's input validation. Traces: aas-deregister-target-resource-id-length-edge#task#1 (cluster of 3, also deregister-target-namespace-and-dimension-outside-enum).

Cause 10 of 10: PutScalingPolicy, ResourceId longer than its maximum. AWS: Smithy PutScalingPolicy.ResourceId -> ResourceIdMaxLen1600, @length max 1600. Recording: 400 with the length template at 'resourceId' and limit 1600. Emulator: 400, no Message. Fix: PutScalingPolicy's input validation. Traces: applicationautoscaling-scaling-policy-name-and-resource-id-length-edges#task#3.

Note: none of the 17 currently open application-autoscaling issues covers request-constraint validation; they concern step-scaling activities, cooldowns and tagging.

## Evidence
Representative (cause 1): fixture aas-forecast-request-enum-edges step task#1, GetPredictiveScalingForecast. Expected HTTP 400 with $.Message = "1 validation error detected: Value 'ecs-service' at 'serviceNamespace' failed to satisfy constraint: Member must satisfy enum value set: [comprehend, rds, sagemaker, appstream, elasticmapreduce, dynamodb, lambda, ecs, cassandra, ec2, neptune, kafka, workspaces, custom-resource, elasticache]". Actual HTTP 400 with $.Message absent (replay detail: "$.Message: missing (expected ..., got None)"). Divergence key service=application-autoscaling|GetPredictiveScalingForecast|status=400->400|keys=$.Message.

The same expected-vs-actual shape holds for all ten causes: expected_status 400 == actual_status 400, error code ValidationException matches, and the ONLY diverging key is the body's message member, which the emulator does not emit. Per-cause expected messages: enum template with values 'ecs-service'/'dynamo-db'/'custom-resources'/'dynamo'/'DynamoDB' at 'serviceNamespace' (causes 1-8) and the "Member must have length less than or equal to 1600" template at 'resourceId' (causes 9-10). Model citations: Smithy ServiceNamespace enum (15 values as listed), ResourceIdMaxLen1600 @length min 1 max 1600, ValidationException { Message: ErrorMessage } @httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the corpus (replay_wire_corpus).
2. Cause 1: POST AnyScaleFrontendService.GetPredictiveScalingForecast with ServiceNamespace="ecs-service" (not an enum value) — fixture aas-forecast-request-enum-edges, step task#1. Observe 400 with a ValidationException carrying no message member instead of the "1 validation error detected: ... Member must satisfy enum value set: [...]" text.
3. Repeat for each other cause with its fixture#step: application-autoscaling-delete-scaling-policy-enum-member-rejections#task#2, application-autoscaling-delete-scheduled-action-enum-edge#task#2, application-autoscaling-describe-scheduled-actions-enum-edge#task#2, application-autoscaling-describe-targets-namespace-and-dimension-outside-enum#task#1, applicationautoscaling-scaling-policy-listing-enum-edges#task#1, applicationautoscaling-scheduled-action-namespace-and-dimension-enum-edges#task#4, describe-scaling-activities-enum-edges#task#1 (enum members), and aas-deregister-target-resource-id-length-edge#task#1, applicationautoscaling-scaling-policy-name-and-resource-id-length-edges#task#3 (ResourceId over 1600 characters).
4. Each returns 400 with the modelled error code but an empty validation message.
