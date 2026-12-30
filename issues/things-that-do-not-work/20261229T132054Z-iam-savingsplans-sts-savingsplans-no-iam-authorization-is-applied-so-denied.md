Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__savingsplans__sts.explicit-deny-on-offering-rates-overrides-wildcard-allow iam__savingsplans__sts.offerings-only-grant-denies-plan-describe iam__savingsplans__sts.list-tags-grant-scoped-to-one-plan-arn-denies-another iam__savingsplans__sts.tag-resource-request-tag-condition-gates-tag-values
Issue-Key: iam__savingsplans__sts.explicit-deny-on-offering-rates-overrides-wildcard-allow|run#16|AssertionError|assert refused == want, f"offering rates under an explicit Deny: expected {want!r}, got {refused!r}"
Issue-Key: iam__savingsplans__sts.offerings-only-grant-denies-plan-describe|run#18|AssertionError|assert denied == want, f"DescribeSavingsPlans without its action: expected {want!r}, got {denied!r}"
Issue-Key: iam__savingsplans__sts.list-tags-grant-scoped-to-one-plan-arn-denies-another|run#22|AssertionError|assert denied == want, f"a plan ARN outside the grant: expected {want!r}, got {denied!r}"
Issue-Key: iam__savingsplans__sts.tag-resource-request-tag-condition-gates-tag-values|run#19|AssertionError|assert other_value == denial, f"a different tag value: expected {denial!r}, got {other_value!r}"
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.savingsplans#AWSSavingsPlan com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# savingsplans: no IAM authorization is applied, so denied calls succeed or report ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlans

## Description
1 cause.

Cause 1 of 1: savingsplans operations are served without evaluating the caller's identity-based policy. The gap shows up two ways — a call that policy forbids succeeds, and for the resource-scoped operations the existence check runs first and answers ResourceNotFoundException where AWS answers AccessDeniedException.

AWS: every savingsplans API is authorized before the request is executed, and an unauthorized caller gets HTTP 403 AccessDeniedException whose message is "User: <session-arn> is not authorized to perform: savingsplans:<Action> on resource: <resource-arn> because no identity-based policy allows the savingsplans:<Action> action", or, when an explicit Deny matches, "... on resource: <resource-arn> with an explicit deny in an identity-based policy". Fixed text as quoted; the session ARN, the action name and the resource ARN (for non-resource actions the operation's own ARN form, e.g. arn:<partition>:savingsplans:<region>:<account>:/DescribeSavingsPlansOfferingRates; for plan actions arn:<partition>:savingsplans::<account>:savingsplan/<id> or /*) come from the request. Authorization precedes resource resolution, so a caller with no grant for a plan ARN sees AccessDeniedException, never the plan's absence. Smithy: the savingsplans model declares only ValidationException/InternalServerException (plus ResourceNotFoundException on the plan-scoped actions) — AccessDeniedException is the service-common IAM refusal the recordings show. Reference: https://docs.aws.amazon.com/service-authorization/latest/reference/list_awssavingsplans.html.

Emulator: DescribeSavingsPlansOfferingRates under an explicit Deny answers 200 with results; DescribeSavingsPlans with no grant for that action answers 200 with an empty list; ListTagsForResource and TagResource for a plan ARN outside the grant answer ('ResourceNotFoundException', "Resource with resourceArn: <arn> doesn't exist") — the existence check ran and the policy never did.

Why: a client cannot scope Savings Plans access at all — neither an explicit Deny nor a missing grant has any effect, and callers that branch on AccessDeniedException versus ResourceNotFoundException (retry, report, escalate) take the wrong branch and leak the existence or absence of plans to principals that may not see them.

Fix: the savingsplans service's request authorization — evaluate the caller's identity-based policy (including explicit Deny and the aws:RequestTag condition the TagResource check uses) for every operation, and order the decision before the plan-existence lookup.

Traces: iam__savingsplans__sts.explicit-deny-on-offering-rates-overrides-wildcard-allow, iam__savingsplans__sts.offerings-only-grant-denies-plan-describe, iam__savingsplans__sts.list-tags-grant-scoped-to-one-plan-arn-denies-another, iam__savingsplans__sts.tag-resource-request-tag-condition-gates-tag-values

## Evidence
DescribeSavingsPlansOfferingRates under an explicit Deny — expected ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: savingsplans:DescribeSavingsPlansOfferingRates on resource: arn:aws:savingsplans:<region>:<account>:/DescribeSavingsPlansOfferingRates with an explicit deny in an identity-based policy'); got ('ok', ['Lambda']).
DescribeSavingsPlans without the action — expected ('AccessDeniedException', '... on resource: arn:aws:savingsplans::<account>:savingsplan/* because no identity-based policy allows the savingsplans:DescribeSavingsPlans action'); got ('ok', []).
ListTagsForResource on a plan ARN outside the grant — expected ('AccessDeniedException', '... savingsplans:ListTagsForResource on resource: arn:aws:savingsplans::<account>:savingsplan/<id> because no identity-based policy allows ...'); got ('ResourceNotFoundException', "Resource with resourceArn: arn:aws:savingsplans::<account>:savingsplan/<id> doesn't exist").
TagResource with a tag value the aws:RequestTag condition forbids — expected the analogous AccessDeniedException for savingsplans:TagResource; got the same ResourceNotFoundException.

## Steps to Reproduce
1. Create roles trusted by the account root with, respectively: savingsplans:* plus an explicit Deny on DescribeSavingsPlansOfferingRates; an offerings-only grant; ListTagsForResource granted on one plan ARN only; TagResource granted under Condition StringEquals aws:RequestTag/<key>=<value>.
2. AssumeRole each and make the corresponding call (offering rates, DescribeSavingsPlans, ListTagsForResource on another plan ARN, TagResource with a different tag value).
3. Each must answer AccessDeniedException with the message above; observe HTTP 200 results or ResourceNotFoundException instead.
