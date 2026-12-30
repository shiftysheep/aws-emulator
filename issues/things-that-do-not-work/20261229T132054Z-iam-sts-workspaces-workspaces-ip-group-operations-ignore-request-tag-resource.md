Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts__workspaces.create-ip-group-request-tag-condition-mismatch-denied iam__sts__workspaces.delete-ip-group-resource-tag-condition-mismatch-denied iam__sts__workspaces.delete-tags-grant-on-one-ip-group-arn-other-group-denied
Issue-Key: iam__sts__workspaces.create-ip-group-request-tag-condition-mismatch-denied|_refusal#19|AssertionError|raise AssertionError(f"the call should have been refused, yet it returned {got!r}")
Issue-Key: iam__sts__workspaces.delete-ip-group-resource-tag-condition-mismatch-denied|_refusal#20|AssertionError|raise AssertionError(f"the call should have been refused, yet it returned {got!r}")
Issue-Key: iam__sts__workspaces.delete-tags-grant-on-one-ip-group-arn-other-group-denied|_refusal#20|AssertionError|raise AssertionError(f"the call should have been refused, yet it returned {got!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615 com.amazonaws.workspaces#WorkspacesService
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# workspaces: IP-group operations ignore request-tag, resource-tag and resource-ARN scoping in the caller's policy

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIpGroup

## Description
3 causes.

Cause 1 of 3: aws:RequestTag/<key> is not evaluated for CreateIpGroup.
AWS: a role allowed workspaces:CreateIpGroup only under Condition StringEquals aws:RequestTag/<key> = blue may create a group tagged blue and is refused a group tagged red with HTTP 403 AccessDeniedException: "User: <session-arn> is not authorized to perform: workspaces:CreateIpGroup on resource: arn:<partition>:workspaces:<region>:<account>:workspaceipgroup/* because no identity-based policy allows the workspaces:CreateIpGroup action" (fixed text as quoted; session ARN, partition, region, account and action from the request), and the refused create leaves no group behind. Reference: https://docs.aws.amazon.com/service-authorization/latest/reference/list_amazonworkspaces.html, https://docs.aws.amazon.com/IAM/latest/UserGuide/access_tags.html.
Emulator: the red-tagged create succeeds, returning {'GroupId': 'wsipg-00000001'}.
Why: tag-on-create governance (the mechanism that forces resources to be born with the right owner/team tag) has no effect, and the refused resource actually exists.
Fix: the CreateIpGroup handler's authorization step in the workspaces service — populate aws:RequestTag from the request's Tags.
Traces: iam__sts__workspaces.create-ip-group-request-tag-condition-mismatch-denied

Cause 2 of 3: aws:ResourceTag/<key> is not evaluated for DeleteIpGroup.
AWS: a role allowed workspaces:DeleteIpGroup only where the group's own tag matches is refused for a group tagged otherwise, with the same AccessDeniedException message shape naming workspaces:DeleteIpGroup and the group's ARN; the group survives.
Emulator: DeleteIpGroup returns an empty success response ({}) and the group is deleted.
Why: resource-tag conditions are the usual way to keep one team from deleting another's groups; with the key missing, a destructive call AWS refuses destroys state.
Fix: the DeleteIpGroup handler's authorization step in the workspaces service — populate aws:ResourceTag from the group's tags.
Traces: iam__sts__workspaces.delete-ip-group-resource-tag-condition-mismatch-denied

Cause 3 of 3: the resource ARN of a grant is not matched for DeleteTags.
AWS: a grant of workspaces:DeleteTags on ONE IP group's ARN does not cover a second group; the call for the other group is refused AccessDeniedException naming workspaces:DeleteTags and that group's ARN, and its tags are untouched.
Emulator: DeleteTags returns an empty success response ({}) and the other group's tags are removed.
Why: per-resource scoping of tag mutation does not hold, so a caller can strip tags from resources outside its grant — including the very tags other conditions depend on.
Fix: the DeleteTags handler's authorization step in the workspaces service — match the request's ResourceId against the grant's resource ARN.
Traces: iam__sts__workspaces.delete-tags-grant-on-one-ip-group-arn-other-group-denied

## Evidence
CreateIpGroup tagged red under an aws:RequestTag=blue condition — expected ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: workspaces:CreateIpGroup on resource: arn:aws:workspaces:<region>:<account>:workspaceipgroup/* because no identity-based policy allows the workspaces:CreateIpGroup action'); got {'GroupId': 'wsipg-00000001'}.
DeleteIpGroup on a group whose tag the condition excludes — expected the analogous refusal; got {} (success).
DeleteTags on a group outside the grant's resource ARN — expected the analogous refusal; got {} (success).

## Steps to Reproduce
1. Create a role trusted by the account root; attach a policy allowing workspaces:DescribeIpGroups on * and CreateIpGroup/CreateTags on * only under Condition StringEquals aws:RequestTag/<team>=blue.
2. AssumeRole; wait until DescribeIpGroups answers; CreateIpGroup with Tags <team>=red -> expect AccessDeniedException, observe a GroupId.
3. Repeat the pattern with DeleteIpGroup conditioned on aws:ResourceTag and with DeleteTags granted on one group's ARN only, calling against the other group -> expect refusals, observe empty successes.
