Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling.delete-scheduled-action-removes-only-the-named-one-and-the-name-is-reusable application-autoscaling.scheduled-action-arn-keeps-its-identity-across-upsert-and-sibling-delete application-autoscaling.scaling-activity-listing-cut-by-max-results-ends-without-a-page-token application-autoscaling.scaling-policy-page-size-below-ten-truncates-without-a-token application-autoscaling.tag-operations-on-a-policy-or-scheduled-action-arn-rejected application-autoscaling.tag-resource-past-fifty-with-existing-tags-rejected
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling.delete-scheduled-action-removes-only-the-named-one-and-the-name-is-reusable|run#18|AssertionError|assert gone_arn == (
Issue-Key: application-autoscaling.scheduled-action-arn-keeps-its-identity-across-upsert-and-sibling-delete|run#18|AssertionError|assert ids[(first, _WRITE)] == ids[(second, _WRITE)], (
Issue-Key: application-autoscaling.scaling-activity-listing-cut-by-max-results-ends-without-a-page-token|run#18|AssertionError|assert 'NextToken' not in cut, (
Issue-Key: application-autoscaling.scaling-policy-page-size-below-ten-truncates-without-a-token|run#14|AssertionError|assert len(two) == 2 and set(two) <= names and not two_token, (
Issue-Key: application-autoscaling.tag-operations-on-a-policy-or-scheduled-action-arn-rejected|run#26|AssertionError|assert message == _pattern_message(arn), (
Issue-Key: application-autoscaling.tag-resource-past-fifty-with-existing-tags-rejected|run#19|AssertionError|assert got == ("ValidationException", _LIMIT_MESSAGE), (
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: 1884acb5f5d211115ddaf5310e25740ed959633a

# application-autoscaling: scheduled-action ARNs, MaxResults truncation and tag refusals diverge from AWS (4 causes)

> _Note: this issue was identified against the code base at commit `1884acb5f5d211115ddaf5310e25740ed959633a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScheduledActions

## Description
Four independent root causes in how the application-autoscaling emulator represents scheduled-action identity, truncated listings and tag refusals. Each must be closed separately.

Cause 1 of 4 — the id segment of a ScheduledActionARN is not the scalable target's id.
AWS: recorded behavior (the model types ScheduledAction.ScheduledActionARN only as a string). A scheduled action's ARN takes the form arn:<partition>:autoscaling:<region>:<account>:scheduledAction:<scalableTargetUuid>:resource/<serviceNamespace>/<resourceId>:scheduledActionName/<name>, where <scalableTargetUuid> is the SAME id the target's own ScalableTargetARN ends with (the 32 trailing hex characters of arn:aws:application-autoscaling:<region>:<account>:scalable-target/<...><32 hex>, written in 8-4-4-4-12 groups). Consequences that follow from that: all actions on one scalable target share the segment, actions on two dimensions of the same resource do not, and the segment survives an upsert, a sibling's delete and a re-put under a deleted name. The same id is the "scalable target ID" quoted in ObjectNotFoundException: "No scheduled action found for service namespace: <ns>, scalable target ID: <uuid>, scheduled action name: <name>" (fixed text around three request/state values).
Emulator: mints a fresh unrelated id per scheduled action — the ARN's id segment matches neither the scalable target's ARN id nor the id of a sibling action on the same target.
Why: a client that derives the scalable target from a scheduled action's ARN (or correlates actions on one target by that segment, or diffs ARNs across an upsert) reads a different target than AWS reports, and not-found messages name an id that exists nowhere in the account.
Fix: PutScheduledAction's ARN construction and the scheduled-action state — derive the id segment from the registered scalable target's stored id instead of generating a per-action id, and reuse the same value in DescribeScheduledActions and in DeleteScheduledAction's ObjectNotFoundException message.
Traces: application-autoscaling.delete-scheduled-action-removes-only-the-named-one-and-the-name-is-reusable; application-autoscaling.scheduled-action-arn-keeps-its-identity-across-upsert-and-sibling-delete.

Cause 2 of 4 — a listing truncated by MaxResults returns a NextToken.
AWS: Smithy — DescribeScalingPolicies and DescribeScalingActivities are @paginated with pageSize MaxResults and outputToken NextToken. AWS treats MaxResults below its own page size as a cut, not a page boundary: the call returns at most MaxResults items and NO NextToken, so the remaining items are simply unreachable from that call (MaxResults=0 returns an empty list and no token). A NextToken appears only when the service's own page is full. The item count is the only variable part; the requirement is the absence of the token.
Emulator: returns the truncated item list together with a NextToken — e.g. MaxResults=1 over a target's two scaling activities, and MaxResults=2 over three scaling policies, both come back with NextToken present.
Why: a paginating client (botocore's paginators included) follows the token and walks pages AWS never offers, so it sees a different number of calls and, because the emulator's cut page is also assembled differently, can see items twice or loop; code written against AWS's "small MaxResults truncates" behaviour reads the token as a sign that more results exist.
Fix: the pagination/serializer path shared by DescribeScalingPolicies and DescribeScalingActivities — emit NextToken only when the service-side page size (not the caller's MaxResults) was reached.
Traces: application-autoscaling.scaling-activity-listing-cut-by-max-results-ends-without-a-page-token; application-autoscaling.scaling-policy-page-size-below-ten-truncates-without-a-token.

Cause 3 of 4 — the resourceARN pattern quoted in the tag-operation ValidationException is missing its anchors.
AWS: Smithy — TagResource/ListTagsForResource/UntagResource.ResourceARN targets AmazonResourceName with @pattern ^arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+$. A scaling-policy or scheduled-action ARN fails that pattern, so all three operations answer 400 / ValidationException with "1 validation error detected: Value '<arn>' at 'resourceARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+$". Fixed text: "1 validation error detected: Value '", "' at 'resourceARN' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the modeled pattern quoted verbatim INCLUDING the leading ^ and trailing $; the only variable part is the ARN from the request.
Emulator: refuses correctly with ValidationException but quotes the pattern without its anchors — "... Member must satisfy regular expression pattern: arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+".
Why: the quoted pattern is the contract the client is told to satisfy; stripped of ^ and $ it describes a different (unanchored) regex, so a client that compiles the pattern out of the message to validate ARNs locally accepts ARNs AWS rejects.
Fix: the validation-message formatter for AmazonResourceName in the tag operations — quote the modeled @pattern string verbatim, anchors included.
Traces: application-autoscaling.tag-operations-on-a-policy-or-scheduled-action-arn-rejected.

Cause 4 of 4 — exceeding the 50-tag limit is refused with TooManyTagsException instead of ValidationException.
AWS: TagResource models both TooManyTagsException and ValidationException (both httpError 400); recorded behavior shows that a TagResource whose keys would take a scalable target past 50 user tags is refused with 400 / ValidationException and message "The resultant tag set must not have more than 50 user tags." — entirely fixed text, with no request or state value interpolated.
Emulator: answers code TooManyTagsException with message "The request would leave the scalable target carrying 51 tags; a resource holds at most 50" — a code and a wording AWS does not use here, and the message additionally interpolates a computed count AWS never includes.
Why: a client branching on error code (retry/backoff for ValidationException-class input errors, or an except TooManyTagsException handler that AWS never triggers on this path) takes the wrong branch, and log-matching on the documented sentence fails.
Fix: TagResource's tag-limit validation — raise ValidationException with the fixed message above when the resulting tag set would exceed 50 user tags.
Traces: application-autoscaling.tag-resource-past-fifty-with-existing-tags-rejected.

## Evidence
Cause 1: delete-scheduled-action-removes-only-the-named-one-and-the-name-is-reusable — expected ScheduledActionARN 'arn:aws:autoscaling:<region>:<account>:scheduledAction:<uuid of the target's ScalableTargetARN>:resource/dynamodb/table/<table>:scheduledActionName/<name>'; actual ARN carries an id segment unrelated to the ScalableTargetARN returned by RegisterScalableTarget ("the scheduled action ARN does not name the target UUID, resource and action name"). scheduled-action-arn-keeps-its-identity-across-upsert-and-sibling-delete — two actions put on the SAME dynamodb:table:WriteCapacityUnits target came back with different id segments ("two actions on the write-capacity target carry different id segments"); AWS gives both the target's id.

Cause 2: scaling-activity-listing-cut-by-max-results-ends-without-a-page-token — DescribeScalingActivities(MaxResults=1) over a target holding exactly 2 activities: expected 1 activity and no NextToken; actual 1 activity WITH NextToken. scaling-policy-page-size-below-ten-truncates-without-a-token — DescribeScalingPolicies(MaxResults=2) over 3 policies: expected two of ['step-0','step-1','step-2'] and no token; actual ['step-0','step-1'] with NextToken present.

Cause 3: tag-operations-on-a-policy-or-scheduled-action-arn-rejected — expected message "1 validation error detected: Value '<policyArn>' at 'resourceARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+$"; actual the same text ending "...pattern: arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+" (no ^ , no $).

Cause 4: tag-resource-past-fifty-with-existing-tags-rejected — adding 10 keys to a target already holding 41 user tags: expected ('ValidationException', 'The resultant tag set must not have more than 50 user tags.'); actual ('TooManyTagsException', 'The request would leave the scalable target carrying 51 tags; a resource holds at most 50').

## Steps to Reproduce
1. Replay application-autoscaling.delete-scheduled-action-removes-only-the-named-one-and-the-name-is-reusable and .scheduled-action-arn-keeps-its-identity-across-upsert-and-sibling-delete: register a scalable target, put two scheduled actions on it, and compare each ScheduledActionARN's id segment with the 32 trailing hex of the ScalableTargetARN (Cause 1).
2. Replay application-autoscaling.scaling-activity-listing-cut-by-max-results-ends-without-a-page-token (DescribeScalingActivities MaxResults=1 over 2 activities) and .scaling-policy-page-size-below-ten-truncates-without-a-token (DescribeScalingPolicies MaxResults=2 over 3 policies): both responses carry a NextToken (Cause 2).
3. Replay application-autoscaling.tag-operations-on-a-policy-or-scheduled-action-arn-rejected: call TagResource/ListTagsForResource/UntagResource with a scalingPolicy or scheduledAction ARN and compare the quoted regex in the message with the modeled @pattern (Cause 3).
4. Replay application-autoscaling.tag-resource-past-fifty-with-existing-tags-rejected: TagResource 10 new keys onto a scalable target holding 41 user tags (Cause 4).
