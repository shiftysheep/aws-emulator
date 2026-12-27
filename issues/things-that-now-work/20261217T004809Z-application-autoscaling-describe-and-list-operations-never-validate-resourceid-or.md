Issue-Source: trace-sweep-divergence
Issue-Trace: application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges application-autoscaling-describe-targets-next-token-control-character applicationautoscaling-scaling-policy-listing-pattern-edges applicationautoscaling-scheduled-action-listing-control-character-edges
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|DescribeScalingActivities|4xx->2xx|$.Message
Issue-Key: application-autoscaling|DescribeScalingActivities|4xx->2xx|$.__type
Issue-Key: application-autoscaling|DescribeScalingActivities|4xx->2xx|status
Issue-Key: application-autoscaling|DescribeScalingActivities|4xx->4xx|$.__type
Issue-Key: application-autoscaling|DescribeScalingActivities|4xx->4xx|$.message
Issue-Key: application-autoscaling|DescribeScalableTargets|4xx->4xx|$.__type
Issue-Key: application-autoscaling|DescribeScalableTargets|4xx->4xx|$.message
Issue-Key: application-autoscaling|DescribeScalingPolicies|4xx->2xx|$.__type
Issue-Key: application-autoscaling|DescribeScalingPolicies|4xx->2xx|$.message
Issue-Key: application-autoscaling|DescribeScalingPolicies|4xx->2xx|status
Issue-Key: application-autoscaling|DescribeScalingPolicies|4xx->4xx|$.__type
Issue-Key: application-autoscaling|DescribeScalingPolicies|4xx->4xx|$.message
Issue-Key: application-autoscaling|DescribeScheduledActions|4xx->2xx|$.__type
Issue-Key: application-autoscaling|DescribeScheduledActions|4xx->2xx|$.message
Issue-Key: application-autoscaling|DescribeScheduledActions|4xx->2xx|status
Issue-Key: application-autoscaling|DescribeScheduledActions|4xx->4xx|$.__type
Issue-Key: application-autoscaling|DescribeScheduledActions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# Describe and list operations never validate ResourceId or NextToken patterns

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
Seven net-new causes, all one shared fault: the read-side (Describe*) handlers never apply the @pattern on their ResourceId and NextToken members. A pattern-violating ResourceId is accepted and the listing succeeds with HTTP 200; a pattern-violating NextToken is rejected, but as InvalidNextTokenException rather than ValidationException.

AWS rejects both before any listing work with HTTP 400 / __type ValidationException and the framework message "1 validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the member's pattern>" (the value itself is omitted because it is unprintable). Fixed text is everything outside the brackets; the member name ('resourceId' or 'nextToken') and the pattern come from the model. Smithy citations: DescribeScalingPolicies/DescribeScheduledActions/DescribeScalableTargets/DescribeScalingActivities ResourceId -> ResourceIdMaxLen1600 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$, NextToken -> XmlString with the same @pattern; each op models BOTH ValidationException and InvalidNextTokenException @httpError 400, so they are distinct outcomes.

Cause 1 of 7: DescribeScalingActivities with a ResourceId containing a control character. AWS: 400 ValidationException with the pattern message at 'resourceId'. Emulator: HTTP 200 with a successful listing — no error at all. Why: a client that relies on AWS refusing a corrupted identifier gets a plausible empty/populated result instead and silently proceeds on bad input. Fix: DescribeScalingActivities' input validation. Traces: application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges#task#2.

Cause 2 of 7: DescribeScalingActivities with a NextToken containing a control character. AWS: 400 ValidationException with the pattern message at 'nextToken'. Emulator: 400 __type InvalidNextTokenException, message 'The NextToken value is not valid'. Why: a paginating client retries or restarts pagination on InvalidNextTokenException but must surface a ValidationException as a caller bug; the branch is inverted. Fix: DescribeScalingActivities' input validation, ordered before token decoding. Traces: application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges#task#5.

Cause 3 of 7: DescribeScalableTargets with a NextToken containing a control character. AWS: 400 ValidationException with the pattern message at 'nextToken'. Emulator: 400 InvalidNextTokenException 'The NextToken value is not valid'. Fix: DescribeScalableTargets' input validation. Traces: application-autoscaling-describe-targets-next-token-control-character#task#1.

Cause 4 of 7: DescribeScalingPolicies with a ResourceId violating its pattern. AWS: 400 ValidationException with the pattern message at 'resourceId'. Emulator: HTTP 200, no error. Fix: DescribeScalingPolicies' input validation. Traces: applicationautoscaling-scaling-policy-listing-pattern-edges#task#1.

Cause 5 of 7: DescribeScalingPolicies with a NextToken violating its pattern. AWS: 400 ValidationException with the pattern message at 'nextToken'. Emulator: 400 InvalidNextTokenException 'The NextToken value is not valid'. Fix: DescribeScalingPolicies' input validation. Traces: applicationautoscaling-scaling-policy-listing-pattern-edges#task#3.

Cause 6 of 7: DescribeScheduledActions with a ResourceId containing a control character. AWS: 400 ValidationException with the pattern message at 'resourceId'. Emulator: HTTP 200, no error. Fix: DescribeScheduledActions' input validation. Traces: applicationautoscaling-scheduled-action-listing-control-character-edges#task#1.

Cause 7 of 7: DescribeScheduledActions with a NextToken containing a control character. AWS: 400 ValidationException with the pattern message at 'nextToken'. Emulator: 400 InvalidNextTokenException 'The NextToken value is not valid'. Fix: DescribeScheduledActions' input validation. Traces: applicationautoscaling-scheduled-action-listing-control-character-edges#task#3.

Note: this is the read-side half of the same missing @pattern enforcement reported for the write-side ops in the companion bundle titled 'Pattern-violating identifiers skip validation and fall through to resource lookup'; the two are filed separately because the read-side failures lose the 400 entirely.

## Evidence
Representative (cause 1): fixture application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges step task#2, DescribeScalingActivities. Expected HTTP 400, $.__type = 'ValidationException', $.Message = "1 validation error detected: Value '<resourceId with \x02>' at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*". Actual HTTP 200 with no __type and no message (replay detail: "status: expected 400, got 200"). Divergence key service=application-autoscaling|DescribeScalingActivities|status=400->200|keys=$.Message,$.__type,status.

Status-losing causes (1, 4, 6): expected 400 / ValidationException, actual 200 with a normal listing body.
  - applicationautoscaling-scaling-policy-listing-pattern-edges#task#1 — DescribeScalingPolicies, status=400->200, keys $.__type,$.message,status.
  - applicationautoscaling-scheduled-action-listing-control-character-edges#task#1 — DescribeScheduledActions, status=400->200, keys $.__type,$.message,status.

Wrong-error-code causes (2, 3, 5, 7): expected 400 / 'ValidationException' + "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*"; actual 400 / 'InvalidNextTokenException' + 'The NextToken value is not valid'.
  - application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges#task#5 (DescribeScalingActivities)
  - application-autoscaling-describe-targets-next-token-control-character#task#1 (DescribeScalableTargets)
  - applicationautoscaling-scaling-policy-listing-pattern-edges#task#3 (DescribeScalingPolicies)
  - applicationautoscaling-scheduled-action-listing-control-character-edges#task#3 (DescribeScheduledActions)

Model citations: ResourceIdMaxLen1600 and XmlString both carry @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; DescribeScalingPolicies and DescribeScheduledActions each declare ValidationException and InvalidNextTokenException (both @httpError 400) and are @paginated on NextToken.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the corpus (replay_wire_corpus).
2. Cause 1: call DescribeScalingActivities with a ResourceId containing a raw control character (fixture application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges, step task#2). Observe HTTP 200 instead of 400 ValidationException.
3. Causes 4 and 6: same with DescribeScalingPolicies (applicationautoscaling-scaling-policy-listing-pattern-edges#task#1) and DescribeScheduledActions (applicationautoscaling-scheduled-action-listing-control-character-edges#task#1) — both answer 200.
4. Causes 2, 3, 5, 7: call each Describe op with a NextToken containing a control character (application-autoscaling-describe-scaling-activities-resource-and-token-character-pattern-edges#task#5, application-autoscaling-describe-targets-next-token-control-character#task#1, applicationautoscaling-scaling-policy-listing-pattern-edges#task#3, applicationautoscaling-scheduled-action-listing-control-character-edges#task#3). Each answers __type InvalidNextTokenException / 'The NextToken value is not valid' instead of ValidationException with the pattern message.
