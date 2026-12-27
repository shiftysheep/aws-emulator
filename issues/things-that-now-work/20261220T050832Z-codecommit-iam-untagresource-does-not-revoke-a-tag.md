Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied
Issue-Key: codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied|_wait_admitted#15|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 483bb73379c9231ed28f439219ba0a8d98f8d2c7

# codecommit__iam: UntagResource does not revoke a tag-conditioned GetFile grant — the repository stays readable after its tag is removed

> _Note: this issue was identified against the code base at commit `483bb73379c9231ed28f439219ba0a8d98f8d2c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFile

## Description
One root cause, grounded in failing check codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied. NOTE: open issue 20261216T212543Z-codecommit-iam-codecommit-api-calls-are-served-regardless.md describes the same family (identity policies not evaluated) and lists this check id, but this replay did not report the check as owned by it, so it is filed here with the current evidence; if that issue is still open a fixer can close them together.

=== Cause 1 of 1: a GetFile grant conditioned on aws:ResourceTag keeps admitting the call after UntagResource removes that tag from the repository ===
AWS: recorded behavior only (CodeCommit's tag-based access control; the rule is not in the Smithy model — com.amazonaws.codecommit#GetFile models no authorization error, AccessDeniedException is the generic IAM refusal). A CodeCommit repository has no resource policy, so each request is authorized against the caller's identity policy re-evaluated against the CURRENT resource and its CURRENT tags. With a user whose inline policy is {Effect: Allow, Action: codecommit:GetFile, Resource: '*', Condition: {StringEquals: {'aws:ResourceTag/<key>': <value>}}}, GetFile is admitted on every repository carrying that tag. UntagResource(resourceArn=<repoA>, tagKeys=[<key>]) removes it from that repository only: GetFile on repoA is then refused with AccessDeniedException and the message 'User: <userArn> is not authorized to perform: codecommit:GetFile on resource: <repositoryArn> because no identity-based policy allows the codecommit:GetFile action' — fixed text apart from the caller ARN, the action and the resource ARN, which come from the request — while GetFile on the still-tagged repoB keeps serving its bytes, and re-tagging repoA restores the read.
Emulator: the refusal never arrives. The check's refusal poll (10 attempts, backing off from 1 s) never observes a ClientError from GetFile on the untagged repository, and the check exhausts its 60 s budget inside that loop ('Check timed out after 60.0s'). The untag itself is applied to the tag listing (ListTagsForResource no longer shows the key), so the state change lands — only the authorization decision ignores it. The emulator serves the file bytes where AWS answers HTTP 400 AccessDeniedException with the sentence above.
Why: tag-based access control cannot be validated at all. Revoking a team's access by removing a repository tag — the documented way to do it — silently revokes nothing here, so a client's AccessDeniedException path is never exercised and an operator testing a least-privilege, tag-scoped policy against the emulator gets a false 'still works / nothing changed' signal for what AWS treats as a revocation.
Fix: the codecommit request-authorization layer the GetFile handler calls — resolve the caller's identity policies per request and evaluate aws:ResourceTag/<key> conditions against the repository's tags as they stand at request time, refusing with AccessDeniedException / HTTP 400 carrying AWS's 'because no identity-based policy allows the codecommit:GetFile action' sentence.
Traces: codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 250/307 passed; codecommit__iam 3/4 (1 failed); bootstrap_signal false.

codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied (verdict: mismatch):
  Expected (recorded AWS): after cc.untag_resource(resourceArn=<untagged repo arn>, tagKeys=['access-team']), the tag-conditioned user's get_file(repositoryName=<untagged repo>, filePath='shared.txt') is refused with code 'AccessDeniedException' and a message that starts 'User: arn:' and ends ' because no identity-based policy allows the codecommit:GetFile action', containing 'is not authorized to perform: codecommit:GetFile on resource: ', ':user/<user> ' and 'on resource: <untagged repo arn> '; the same user still reads the repository that kept the tag; re-tagging restores the read.
  Actual (emulator): 'Error: Check timed out after 60.0s' — GetFile on the untagged repository keeps being served, so the check's bounded refusal poll (10 backed-off attempts) never captures a refusal and the budget expires inside it. The check's own positive controls (both repositories readable while both carry the tag) passed first, and the untag is reflected in ListTagsForResource, so neither setup nor the tag write is the divergence.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Create two repositories, each tagged {'access-team': <team>}, and put_file 'shared.txt' on 'main' in each.
3. iam.create_user + create_access_key; put_user_policy with {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"codecommit:GetFile","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/access-team":"<team>"}}}]}.
4. With that user's credentials, get_file 'shared.txt' on both repositories — both must succeed (positive control).
5. cc.untag_resource(resourceArn=<repoA arn>, tagKeys=['access-team']); confirm ListTagsForResource no longer shows it on repoA and still shows it on repoB.
6. Repeat the user's get_file on repoA — expect AccessDeniedException 'User: <userArn> is not authorized to perform: codecommit:GetFile on resource: <repoA arn> because no identity-based policy allows the codecommit:GetFile action'; observe the file bytes instead. get_file on repoB must still succeed; tag_resource(repoA) must restore the read.
7. Re-replay codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied.
