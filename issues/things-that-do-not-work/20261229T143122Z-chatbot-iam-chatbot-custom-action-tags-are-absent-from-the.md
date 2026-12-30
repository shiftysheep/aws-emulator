Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chatbot__iam.null-condition-on-chatbot-prefixed-key-explicitly-denied chatbot__iam.resource-tag-condition-denies-custom-action-with-other-tag-value chatbot__iam.requested-region-condition-denies-list-custom-actions-elsewhere chatbot__iam.tagged-create-custom-action-without-tag-permission-denied
Issue-Key: chatbot|GetCustomAction|AccessDeniedException
Issue-Key: chatbot__iam.requested-region-condition-denies-list-custom-actions-elsewhere|_refusal_once_effective#19|AssertionError|raise AssertionError(f"ListCustomActions stayed allowed outside the region: {result!r}")
Issue-Key: chatbot__iam.tagged-create-custom-action-without-tag-permission-denied|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded with {result!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.chatbot#WheatleyOrchestration_20171011 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Chatbot: custom-action tags are absent from the request context and tag/region conditions are not enforced

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCustomAction, ListCustomActions, CreateCustomAction

## Description
Cause 1 of 3: aws:ResourceTag/<key> is not populated from a custom action's tags, so a Deny guarded by Null on that key always applies and a tag-conditioned Allow never matches.
AWS: recorded behavior only — condition-key population is not in the Smithy model. Per https://docs.aws.amazon.com/chatbot/latest/adminguide/security-iam.html chatbot:GetCustomAction evaluates aws:ResourceTag/<key> from the tags on the named custom action. With a Deny guarded by 'Null': {'aws:ResourceTag/<key>': 'true'} and the action carrying that tag key, the read is ALLOWED; a tag-value-scoped Allow serves the matching action and refuses the other one with AccessDeniedException 'User: <session-arn> is not authorized to perform: chatbot:GetCustomAction on resource: <custom-action-arn> because no identity-based policy allows the chatbot:GetCustomAction action'.
Emulator: the key is never populated, so the Null-guarded Deny fires on the tagged action — GetCustomAction answers AccessDeniedException '... with an explicit deny in an identity-based policy' where the read must succeed — and the tag-scoped Allow refuses the action whose tag matches with '... because no identity-based policy allows the chatbot:GetCustomAction action'.
Why: every tag-based grant or guard on Chatbot resources inverts: permitted reads are refused and the Null-guard escape AWS provides cannot be expressed.
Fix: the chatbot authorization context builder — custom-action tags must be loaded into aws:ResourceTag/* before policy evaluation.
Traces: chatbot__iam.null-condition-on-chatbot-prefixed-key-explicitly-denied, chatbot__iam.resource-tag-condition-denies-custom-action-with-other-tag-value.

Cause 2 of 3: aws:RequestedRegion is not enforced for ListCustomActions.
AWS: a grant conditioned on aws:RequestedRegion equal to one region refuses the same call made against another region's endpoint, with AccessDeniedException naming chatbot:ListCustomActions.
Emulator: ListCustomActions keeps answering 200 with the account's custom-action ARNs outside the granted region.
Why: region-fencing policies are silently ineffective.
Fix: the chatbot handlers' authorization step must set aws:RequestedRegion from the request's region.
Traces: chatbot__iam.requested-region-condition-denies-list-custom-actions-elsewhere.

Cause 3 of 3: CreateCustomAction with Tags is accepted without chatbot:TagResource.
AWS: tag-on-create requires the tagging permission as well as the create permission; without chatbot:TagResource the create is refused with AccessDeniedException and nothing is created.
Emulator: the create is served (200 with CustomActionArn) and the tagged action exists.
Why: a caller restricted from tagging can still create tagged resources, defeating tag-based access control downstream.
Fix: the CreateCustomAction handler must authorize the tagging action for requests carrying Tags.
Traces: chatbot__iam.tagged-create-custom-action-without-tag-permission-denied.

## Evidence
Cause 1: 'botocore.exceptions.ClientError: An error occurred (AccessDeniedException) when calling the GetCustomAction operation: User: <session> is not authorized to perform: chatbot:GetCustomAction on resource: <arn> with an explicit deny in an identity-based policy' raised on the read that must be allowed; and '... because no identity-based policy allows the chatbot:GetCustomAction action' on the read whose resource tag matches the Allow.
Cause 2: "ListCustomActions stayed allowed outside the region: {'CustomActions': ['arn:aws:chatbot::<account>:custom-action/<name>']}".
Cause 3: "expected a refusal, but the call succeeded with {'CustomActionArn': 'arn:aws:chatbot::<account>:custom-action/<name>'}".

## Steps to Reproduce
Cause 1: create a custom action tagged <key>=present; give a role a Deny on chatbot:GetCustomAction guarded by Null on aws:ResourceTag/<key>; read the action as that role — it is refused.
Cause 2: grant chatbot:ListCustomActions conditioned on aws:RequestedRegion = us-east-1 and call it in us-west-2 — it is served.
Cause 3: call CreateCustomAction with Tags using a principal without chatbot:TagResource — it is served.
