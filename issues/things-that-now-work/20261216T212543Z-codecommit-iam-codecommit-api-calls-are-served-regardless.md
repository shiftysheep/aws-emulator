Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__iam.get-file-without-identity-grant-denied codecommit__iam.rename-moves-repository-out-of-arn-scoped-grant-denied codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied codecommit__iam.user-policy-naming-a-principal-rejected
Issue-Key: codecommit__iam.get-file-without-identity-grant-denied|_refusal#14|AssertionError|raise AssertionError("the call was accepted where AWS refuses it")
Issue-Key: codecommit__iam.rename-moves-repository-out-of-arn-scoped-grant-denied|_refused#27|AssertionError|raise AssertionError("AWS refuses this call, the target accepted it")
Issue-Key: codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied|_wait_refused#21|Timeout|time.sleep(pause)
Issue-Key: codecommit__iam.user-policy-naming-a-principal-rejected|_code_and_message#16|AssertionError|raise AssertionError("the call succeeded; AWS refuses it")
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# codecommit__iam: CodeCommit API calls are served regardless of the caller's IAM identity policy (no grant, stale ARN-scoped grant, dropped tag-conditioned grant), and PutUserPolicy accepts a policy document containing a Principal (2 causes)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFile

## Description
TWO net-new root causes across the four codecommit__iam checks. A fixer must close BOTH before submitting.

=== Cause 1 of 2: CodeCommit authorizes nothing — identity-policy state (absent, ARN-scoped, tag-conditioned) does not change the outcome ===
AWS: recorded behavior (CodeCommit's auth-and-access-control guide; the rules are not in the Smithy model). A CodeCommit repository carries no resource policy of its own, so access is decided entirely by the caller's identity policy, re-evaluated per request against the CURRENT resource:
  - a user whose identity policy grants no read is refused GetFile with AccessDeniedException and the message 'User: <userArn> is not authorized to perform: codecommit:GetFile on resource: <repositoryArn> because no identity-based policy allows the codecommit:GetFile action' (fixed text; the caller ARN, action and resource ARN come from the request and the policy);
  - renaming a repository changes its ARN, so a grant naming the OLD ARN no longer covers it and the same call is refused;
  - UntagResource removes a repository's tag, so a grant conditioned on that tag (aws:ResourceTag) stops covering that repository while still covering the others that keep the tag.
Emulator: all three calls are served. GetFile without any grant returned the file bytes; the renamed repository was still read through the stale ARN-scoped grant; the untagged repository was still read through the tag-conditioned grant. Each check's positive control (the same call under a valid grant) passes, so the emulator admits every caller instead of evaluating policy.
Why: least-privilege policies cannot be validated and every deny path is unobservable — a client's AccessDeniedException handling is never exercised, and a rename or an untag that revokes access in AWS silently revokes nothing here, so a user believes a scoped policy works when it does not.
Fix: the request-authorization layer the codecommit handlers call before executing an operation — resolve the caller's identity policies, evaluate action + current resource ARN + resource-tag conditions per request, and refuse with AccessDeniedException/400 carrying AWS's sentence.
Traces: codecommit__iam.get-file-without-identity-grant-denied, codecommit__iam.rename-moves-repository-out-of-arn-scoped-grant-denied, codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied.

=== Cause 2 of 2: IAM PutUserPolicy accepts an inline user policy whose statement carries a Principal ===
AWS: recorded behavior (an identity policy has the identity it is attached to as its implicit principal, so a Principal element is not allowed in one). PutUserPolicy with a statement containing Principal is refused with MalformedPolicyDocument; the same statement WITHOUT the Principal is accepted and then admits GetFile for that user and no other.
Emulator: the call succeeds — the malformed document is stored.
Why: a template or generated policy that confuses a resource policy with an identity policy is accepted, so the error AWS raises at policy-write time surfaces nowhere; worse, the stored document gives a false impression that principal-scoped identity policies are supported.
Fix: policy-document validation in the IAM service's PutUserPolicy handler (reject a Principal/NotPrincipal element in an identity policy with MalformedPolicyDocument before storing).
Traces: codecommit__iam.user-policy-naming-a-principal-rejected.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit__iam 0/4, 4 failed; bootstrap_signal false).

- codecommit__iam.get-file-without-identity-grant-denied (mismatch): AssertionError 'the call was accepted where AWS refuses it' — GetFile served to a user whose identity policy grants no read.
- codecommit__iam.rename-moves-repository-out-of-arn-scoped-grant-denied (mismatch): AssertionError 'AWS refuses this call, the target accepted it' — after UpdateRepositoryName the grant naming the old ARN still admitted the call.
- codecommit__iam.untag-drops-tag-grant-on-that-repository-only-denied (mismatch): AssertionError 'the call succeeded; AWS refuses it' — after UntagResource the tag-conditioned grant still admitted the call on that repository.
- codecommit__iam.user-policy-naming-a-principal-rejected (mismatch): AssertionError 'the call succeeded; AWS refuses it' — PutUserPolicy stored an identity policy whose statement carries a Principal; the check expects MalformedPolicyDocument and then verifies the Principal-free grant admits GetFile for that user only.

All four checks create their own IAM users/roles and repositories and run a positive control first, so the divergence is the authorization decision itself, not setup.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1a: create a repository with a file; create an IAM user with NO codecommit grant and an access key; call get_file with that user's credentials — expect AccessDeniedException 'User: <userArn> is not authorized to perform: codecommit:GetFile on resource: <repositoryArn> because no identity-based policy allows the codecommit:GetFile action'; observe the file bytes.
3. Cause 1b: grant codecommit:GetFile on the repository's ARN, confirm the read works, then update_repository_name to a new name and repeat the read — expect AccessDeniedException naming the NEW ARN; observe success.
4. Cause 1c: tag two repositories, grant reads conditioned on that tag, confirm both read, untag one, then repeat both reads — expect only the untagged one to be refused; observe both served.
5. Cause 2: iam.put_user_policy with {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"<user arn>"},"Action":"codecommit:GetFile","Resource":"<repo arn>"}]} — expect MalformedPolicyDocument; observe success.
6. Re-replay the four check ids in trace_ids; all must pass.
