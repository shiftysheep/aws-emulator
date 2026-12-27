Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-compared-commit-comment-without-before-commit
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-compared-commit-comment-without-before-commit
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|PostCommentForComparedCommit|4xx->2xx|$.__type
Issue-Key: codecommit|PostCommentForComparedCommit|4xx->2xx|$.message
Issue-Key: codecommit|PostCommentForComparedCommit|4xx->2xx|status
Issue-Key: codecommit|GetCommentsForComparedCommit|4xx->2xx|$.__type
Issue-Key: codecommit|GetCommentsForComparedCommit|4xx->2xx|$.message
Issue-Key: codecommit|GetCommentsForComparedCommit|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# Compared-commit comment operations accept a non-initial afterCommitId with no beforeCommitId (2 causes)

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostCommentForComparedCommit

## Description
TWO net-new root causes sharing one missing rule: on the compared-commit comment pair, beforeCommitId may be omitted ONLY when afterCommitId is the repository's initial commit. The emulator never evaluates that rule, so it serves 200 where AWS refuses with 400. A fixer must close BOTH.

=== Cause 1 of 2: PostCommentForComparedCommit without beforeCommitId ===
AWS: Smithy PostCommentForComparedCommit - beforeCommitId is optional, afterCommitId is @required; the operation models InvalidCommitIdException (client, httpError 400 [defaulted]). Recorded behavior: when beforeCommitId is omitted and the supplied afterCommitId is NOT the repository's initial (parentless) commit, the call is refused with HTTP 400, __type 'InvalidCommitIdException' and message 'Commit Id : <afterCommitId> is not the initial commit in the repository.' - fixed text around one variable, <afterCommitId>, the full commit id taken from the request (the 40-hex value of a single run is not part of the template; note the space before the colon, which is AWS's).
Emulator: HTTP 200 with a normal PostCommentForComparedCommit output - the comment is created and persisted, and neither $.__type nor $.message is present.
Why: AWS treats an omitted beforeCommitId as 'compare against the beginning of history', which is only meaningful for the initial commit. The emulator silently invents a comparison base, so a client that forgets beforeCommitId gets a comment attached to a diff AWS would never have produced, and the error-handling branch for InvalidCommitIdException is never exercised. The divergence is state-changing, not cosmetic.
Fix: the beforeCommitId/afterCommitId precondition in the PostCommentForComparedCommit handler - when beforeCommitId is absent, verify from repository state that afterCommitId is the initial commit and otherwise raise InvalidCommitIdException with AWS's message before any comment is stored.
Traces: codecommit-compared-commit-comment-without-before-commit#task#5.

=== Cause 2 of 2: GetCommentsForComparedCommit without beforeCommitId ===
AWS: GetCommentsForComparedCommit likewise takes an optional beforeCommitId with a @required afterCommitId and models InvalidCommitIdException (client, 400). Recorded behavior: with beforeCommitId omitted and a non-initial afterCommitId the read is refused with HTTP 400, __type 'InvalidCommitIdException' and the same message template 'Commit Id : <afterCommitId> is not the initial commit in the repository.'
Emulator: HTTP 200 with a comments payload and no error members.
Why: the read path accepts an argument combination AWS rejects, so a caller is handed a comment list for a comparison that does not exist on AWS; a client whose code path depends on the refusal never sees it.
Fix: the same precondition in the GetCommentsForComparedCommit handler's validation; if the check is factored into one helper, one correction closes both causes, but BOTH fixture steps must be re-replayed.
Traces: codecommit-compared-commit-comment-without-before-commit#task#7.

Not covered by any open issue: 20261209T140712Z-codecommit-pull-request-and-batch-operations-return-the.md carries the wrong-status/shape defects for the batch and pull-request operations and holds no replay key for either step here; the other open CodeCommit comment issue, 20261022T213415Z-codecommit-putcommentreaction-is-a-501-stub-cmk-disablement.md, concerns PutCommentReaction and two unrelated message templates.

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 1216 steps, 1141 passed, 75 mismatched, score 93.8%). Both causes are verdict 'mismatch' with expected_status 400 and actual_status 200.

1. PostCommentForComparedCommit - codecommit-compared-commit-comment-without-before-commit#task#5: status expected 400, got 200; $.__type missing (expected 'InvalidCommitIdException'); $.message missing (expected 'Commit Id : 97af5d1e57858f0100fbd84dfaf122cfa13a990a is not the initial commit in the repository.' - the 40-hex id is the afterCommitId the step sent, the rest is fixed text).
2. GetCommentsForComparedCommit - codecommit-compared-commit-comment-without-before-commit#task#7: status expected 400, got 200; $.__type missing (expected 'InvalidCommitIdException'); $.message missing (expected the same sentence for the same afterCommitId).

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - PostCommentForComparedCommit input: beforeCommitId -> CommitId (optional), afterCommitId -> CommitId (required); errors include InvalidCommitIdException (errorKind client, httpError 400 [defaulted]) alongside CommitDoesNotExistException and CommitIdRequiredException. GetCommentsForComparedCommit carries the same optional/required split and the same error.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout; point an AWS client at its data listener.
2. Create a repository and push at least TWO commits, so the tip commit is not the initial commit.
3. Call post_comment_for_compared_commit(repositoryName=<repo>, afterCommitId=<tip commit id>, content='x') with NO beforeCommitId. AWS answers HTTP 400 InvalidCommitIdException with 'Commit Id : <tip commit id> is not the initial commit in the repository.'; the emulator answers HTTP 200 and stores the comment (cause 1).
4. Call get_comments_for_compared_commit(repositoryName=<repo>, afterCommitId=<tip commit id>) with NO beforeCommitId. AWS answers the same 400; the emulator answers HTTP 200 with a comment list (cause 2).
5. Re-replay codecommit-compared-commit-comment-without-before-commit#task#5 and #task#7; both must pass.
