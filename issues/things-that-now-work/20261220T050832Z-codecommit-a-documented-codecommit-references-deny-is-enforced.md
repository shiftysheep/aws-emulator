Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.reference-condition-key-denies-api-writes-to-a-protected-branch codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|PutFile|AccessDeniedException
Issue-Key: codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit|run#28|Timeout|time.sleep(min(2 * 2 ** attempt, 20))
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 483bb73379c9231ed28f439219ba0a8d98f8d2c7

# CodeCommit: a documented codecommit:References Deny is enforced against API writes AWS does not gate, and the 1,200-branch ListBranches pagination scenario never completes (2 causes)

> _Note: this issue was identified against the code base at commit `483bb73379c9231ed28f439219ba0a8d98f8d2c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
TWO net-new root causes in the codecommit emulator, each grounded in a failing behavioral check of this suite. A fixer must close BOTH before submitting.

=== Cause 1 of 2: PutFile (and DeleteFile / MergeBranchesByThreeWay) are refused with AccessDeniedException when the documented `codecommit:References` Deny is attached — AWS does not gate these API actions with that condition key ===
Failing check: codecommit.reference-condition-key-denies-api-writes-to-a-protected-branch.
AWS: recorded behavior only — the `codecommit:References` condition key is documented for the GIT transport authorization path (https://docs.aws.amazon.com/codecommit/latest/userguide/how-to-conditional-branch.html), and the Smithy model confirms the API side carries no authorization refusal for this operation: com.amazonaws.codecommit#PutFile models only the branch/path/parent-commit/encryption error classes (BranchDoesNotExistException, InvalidBranchNameException, ParentCommitIdOutdatedException, EncryptionKey* …) and no AccessDeniedException at all. With the documented statement attached to the caller's role — Deny on codecommit:PutFile, codecommit:DeleteFile, codecommit:MergeBranchesByThreeWay on the repository ARN, Condition {StringEqualsIfExists: {codecommit:References: ["refs/heads/main"]}, Null: {codecommit:References: "false"}} — all three API writes to refs/heads/main SUCCEED: PutFile returns a new commitId and GetFile at main serves the written bytes; DeleteFile returns a new commitId and GetFile at main then answers FileDoesNotExistException with the message 'Could not find path <filePath>' (fixed text 'Could not find path ' plus the requested path); MergeBranchesByThreeWay(targetBranch='main') creates a merge commit and the source branch's file reads back at main. The condition key is not populated for API actions, so the Deny never matches; the same role's Allow-only policy is the positive control and works on an unprotected branch.
Emulator: the first write made by the restricted session after the Deny is attached is refused — PutFile answers AccessDeniedException with the message 'User: <assumed-role session ARN> is not authorized to perform: codecommit:PutFile on resource: <repository ARN> with an explicit deny in an identity-based policy'. The fixed text of that message is 'User: ' … ' is not authorized to perform: codecommit:PutFile on resource: ' … ' with an explicit deny in an identity-based policy'; the session ARN and repository ARN are values taken from the request and from emulator state. So the emulator supplies codecommit:References to the API write path and lets the documented git-push Deny match there. (Open issue 20261216T212543Z-codecommit-iam-codecommit-api-calls-are-served-regardless reports the OPPOSITE direction — plain identity policies not evaluated at all — and does not cover this over-enforcement of the References condition key on API operations; open issue 20261113T173230Z-codecommit-2-net-new-behavioral-causes-mergebranchesbyfastforward-refuses covers the References key on the GIT push path only.)
Why: branch protection written from AWS's documented form is meant to constrain git pushes only. A client that keeps that policy attached and writes through the API finds every seed commit, automated PutFile/DeleteFile and three-way merge onto the protected branch refused against the emulator while the identical policy and calls succeed on AWS — and, in the other direction, a user is led to believe API-level branch protection is enforceable through `codecommit:References`, which AWS does not do.
Fix: the request-authorization hook the codecommit PutFile, DeleteFile and MergeBranchesByThreeWay handlers call — the codecommit:References condition key must be contributed only by the git transport (GitPush/GitPull) authorization path and must be absent from the request context of API write operations, so a Deny carrying StringEqualsIfExists/Null on it cannot match them.
Traces: codecommit.reference-condition-key-denies-api-writes-to-a-protected-branch.

=== Cause 2 of 2: the large-reference-set ListBranches scenario never completes — no listing, no per-branch commit and no unissued-token refusal is ever observable ===
Failing check: codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit.
AWS: Smithy (com.amazonaws.codecommit#ListBranches) models the operation as paginated (inputToken nextToken, outputToken nextToken, items branches) and models InvalidContinuationTokenException (client, HTTP 400). Recorded behavior: one `git push refs/heads/*:refs/heads/*` of ~1,201 references to the announced cloneUrlHttp succeeds (authenticated by an IAM service-specific CodeCommit credential for a user allowed only codecommit:GitPush/GitPull on that repository); ListBranches followed to the end then lists exactly those branches, each exactly once, within a bounded number of pages; GetBranch on branches sampled across the set reports the commit each reference was pushed at; and a nextToken the service never issued is refused with InvalidContinuationTokenException whose message is EMPTY (this operation sends no message for that error class).
Emulator: the check ends 'Error: Check timed out after 60.0s' — it never reaches any of those assertions, so the emulator produces neither a completed multi-reference push nor an observable branch listing for a large reference set, and the unissued-token refusal is never exercised either. Hypothesis: the bounded git push retry loop against the announced cloneUrlHttp never completes, the same transport open issues 20261204T022059Z-codecommit-git-smart-http-push-to-the-announced.md and 20261025T040000Z-codecommit-announced-clone-url-is-served-with-an-untrusted-certificate.md describe; neither of those carries this check's replay key and neither covers ListBranches pagination over a large reference set, which is what this check grades.
Why: a client cannot enumerate branches of a realistically sized repository at all. Pagination-following code (follow nextToken until absent, de-duplicate, then resolve each branch) and its error handling for a stale/forged token are untestable, and a bulk push of many references — the normal way such a repository is created — does not finish.
Fix: the git smart-HTTP receive-pack path serving the announced cloneUrlHttp (it must accept a push carrying many references from a principal authenticated with IAM service-specific CodeCommit credentials) and the ListBranches handler's pagination — page the repository's refs/heads namespace under a token, emit each branch once across the pages, and refuse a token it did not issue with InvalidContinuationTokenException and no message.
Traces: codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 250/307 passed; codecommit 206/235 (29 failed), bootstrap_signal false. Both causes below are the only codecommit failures in this run that the report marked neither 'ALREADY FILED' nor 'OWNED by'.

Cause 1 — codecommit.reference-condition-key-denies-api-writes-to-a-protected-branch (verdict: error):
  Expected (recorded AWS): with the Deny attached, restricted.put_file(repositoryName=<repo>, branchName='main', filePath='landed-with-deny-attached.txt', fileContent=..., parentCommitId=<main tip>) returns a NEW commitId; GetFile at main serves those bytes; DeleteFile then removes 'deletable.txt' (GetFile answers FileDoesNotExistException 'Could not find path deletable.txt'); MergeBranchesByThreeWay(targetBranch='main') creates a merge commit and 'feature-only.txt' reads back at main; GetBranch('main') reports the last of the three commits.
  Actual (emulator): botocore.exceptions.ClientError: An error occurred (AccessDeniedException) when calling the PutFile operation: User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: codecommit:PutFile on resource: arn:aws:codecommit:<region>:<account>:<repository> with an explicit deny in an identity-based policy. (ARNs are per-run values; the fixed text is the sentence around them.) The check issues each of the three calls exactly once with no retry-on-denial, and its positive control — the same role writing to the unprotected 'feature' branch under the Allow-only policy — succeeded, so setup and credential propagation are not the cause; the divergence is the authorization decision for the API action.

Cause 2 — codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit (verdict: mismatch):
  Expected (recorded AWS): the 1,201-reference push exits 0 (retried a bounded number of times while the fresh git credential propagates), ListBranches followed to the end returns every pushed branch exactly once in <= 50 calls, GetBranch on the sampled branches matches the commit each was created at, and ListBranches(nextToken='c2ltMnJlYWwtYnJhbmNoLXRva2Vu') is refused with ('InvalidContinuationTokenException', '').
  Actual (emulator): 'Error: Check timed out after 60.0s' — no assertion in the check was reached.

## Steps to Reproduce
Cause 1:
1. Clone the repo, build and boot the emulator, point botocore at it.
2. create_repository; put_file README.md on 'main'; create_branch 'feature' from that commit; put_file a divergent file on 'feature'; put_file 'deletable.txt' on 'main'.
3. iam.create_role assumable by the account root; put_role_policy with an Allow of codecommit:GetBranch/GetFile/GetFolder/GetCommit/GetMergeOptions/GetMergeConflicts/ListBranches/PutFile/DeleteFile/MergeBranchesByThreeWay on the repository ARN; sts.assume_role and build a codecommit client from the session credentials.
4. Positive control: that session put_file on 'feature' — must succeed.
5. put_role_policy again, adding {Sid: DenyWritesToMain, Effect: Deny, Action: [codecommit:PutFile, codecommit:DeleteFile, codecommit:MergeBranchesByThreeWay], Resource: <repo arn>, Condition: {StringEqualsIfExists: {codecommit:References: ["refs/heads/main"]}, Null: {codecommit:References: "false"}}}.
6. As that session, put_file on branch 'main' — expect a new commitId (AWS does not populate codecommit:References for API actions); observe AccessDeniedException '... with an explicit deny in an identity-based policy'. Then delete_file and merge_branches_by_three_way(targetBranch='main') — both must also land.
7. Re-replay codecommit.reference-condition-key-denies-api-writes-to-a-protected-branch.

Cause 2:
1. create_repository; create an IAM user allowed only codecommit:GitPush/GitPull on that repository ARN and an IAM service-specific credential for codecommit.amazonaws.com.
2. git init, two commits, `git update-ref --stdin` creating 1,200 branches split across the two commits, then one `git push <cloneUrlHttp with the credential> refs/heads/*:refs/heads/*`.
3. Call list_branches repeatedly, following nextToken to the end; assert each branch appears once and the set equals the pushed set; get_branch on a sample and compare commit ids; then call list_branches with a token the service never issued — expect InvalidContinuationTokenException with an empty message.
4. Re-replay codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit.
