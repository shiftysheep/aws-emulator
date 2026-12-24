Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__iam.scalable-target-arn-scopes-a-tag-grant-and-the-sibling-target-denied
Issue-Key: application-autoscaling__iam.scalable-target-arn-scopes-a-tag-grant-and-the-sibling-target-denied|_after_grant_settles#21|Timeout|time.sleep(delay)
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__iam: the scalable-target-ARN-scoped tag grant scenario reaches no verdict — the granted TagResource and the sibling target's AccessDeniedException are never observable

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1 — an IAM policy scoped to one scalable-target ARN is never shown to allow that target's TagResource and deny its sibling's.
AWS: each ScalableDimension of one resource gets its own ScalableTargetARN (arn:aws:application-autoscaling:<region>:<account>:scalable-target/<id>), DescribeScalableTargets reports the same ARNs, and a principal whose identity policy allows application-autoscaling:TagResource/ListTagsForResource on only one of those ARNs can tag and read tags on that target, while the same call on the sibling target's ARN is refused with AccessDeniedException whose message starts with "User: " (the caller's ARN), contains "is not authorized to perform: application-autoscaling:TagResource on resource: " and ends with "because no identity-based policy allows the application-autoscaling:TagResource action" — fixed text with the caller ARN, action and resource ARN taken from the request; the sibling's tags stay unchanged (recorded behavior).
Emulator: the check is killed at its budget ("Check timed out after 60.0s") with no verdict — neither the allowed tagging nor the denied sibling call ever settles, so the ARN-scoped authorization cannot be observed.
Why: a client relying on per-target-ARN IAM scoping has no way to confirm the grant works or that the sibling is denied with AWS's AccessDenied wording; code waiting for the grant to take effect never returns.
Fix: the TagResource/ListTagsForResource authorization path (per-scalable-target-ARN policy evaluation and the AccessDeniedException message) and whichever call in the scenario does not settle.
Traces: the failing check below.

## Evidence
Error: Check timed out after 60.0s — no verdict. Expected: TagResource on the granted dimension's ARN succeeds and lists back {'owner': 'granted-dimension'}; TagResource on the sibling dimension's ARN refused AccessDeniedException with a message 'User: <caller> is not authorized to perform: application-autoscaling:TagResource on resource: <arn> because no identity-based policy allows the application-autoscaling:TagResource action'; the sibling's tags unchanged.

## Steps to Reproduce
Replay check application-autoscaling__iam.scalable-target-arn-scopes-a-tag-grant-and-the-sibling-target-denied: create a DynamoDB table, register both read and write capacity dimensions as scalable targets, mint an IAM principal allowed TagResource/ListTagsForResource only on one target ARN, then call TagResource with those credentials on the granted ARN and on the sibling ARN.
