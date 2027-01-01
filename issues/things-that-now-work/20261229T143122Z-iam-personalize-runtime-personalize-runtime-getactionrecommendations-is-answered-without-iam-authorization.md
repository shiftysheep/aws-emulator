Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__personalize-runtime.get-action-recommendations-campaign-arn-scoped-allow-rejected
Issue-Key: iam__personalize-runtime.get-action-recommendations-campaign-arn-scoped-allow-rejected|run#20|AssertionError|assert refused == ("AccessDeniedException", want), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Personalize Runtime GetActionRecommendations is answered without IAM authorization

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetActionRecommendations

## Description
Cause 1 of 1: a campaign-scoped Allow that does not cover personalize:GetActionRecommendations draws a service error about the campaign instead of the IAM refusal, so the authorization decision is never made.

AWS: recorded behavior only — IAM authorization is not expressed in the Smithy model. GetActionRecommendations is authorized before the campaign is resolved, and a caller whose policy does not allow the action is refused with AccessDeniedException and the message 'User: <caller-arn> is not authorized to perform: personalize:GetActionRecommendations because no identity-based policy allows the personalize:GetActionRecommendations action' — fixed text with the caller ARN and the action, and no 'on resource' clause for this action.

Emulator: the call answers ('InvalidInputException', '<campaign-arn> does not exist or is not active yet.'), i.e. it proceeds to the campaign lookup and reports its state rather than refusing the unauthorized caller.

Why: a client cannot distinguish 'not permitted' from 'campaign not ready', and campaign-scoped runtime grants are inert.

Fix: the GetActionRecommendations handler's authorization step, before the campaign is resolved.

Traces: iam__personalize-runtime.get-action-recommendations-campaign-arn-scoped-allow-rejected.

## Evidence
Expected 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: personalize:GetActionRecommendations because no identity-based policy allows the personalize:GetActionRecommendations action'; got ('InvalidInputException', 'arn:aws:personalize:<region>:<account>:campaign/<name> does not exist or is not active yet.').

## Steps to Reproduce
1. Create a role whose Allow names a campaign ARN but not the GetActionRecommendations action.
2. Call GetActionRecommendations as that role.
3. Observe InvalidInputException about the campaign instead of AccessDeniedException.
