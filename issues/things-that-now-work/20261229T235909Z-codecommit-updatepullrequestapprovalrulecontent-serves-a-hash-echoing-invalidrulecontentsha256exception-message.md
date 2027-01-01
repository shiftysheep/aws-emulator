Issue-Source: trace-sweep-divergence
Issue-Trace: pull-request-approval-rule-content-update-and-stale-hash
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pull-request-approval-rule-content-update-and-stale-hash
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|UpdatePullRequestApprovalRuleContent|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 158b653e3f8dc419a671080268f81968e8e5cef0

# codecommit UpdatePullRequestApprovalRuleContent serves a hash-echoing InvalidRuleContentSha256Exception message instead of AWS's fixed sentence

> _Note: this issue was identified against the code base at commit `158b653e3f8dc419a671080268f81968e8e5cef0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePullRequestApprovalRuleContent

## Description
Cause 1 of 1: UpdatePullRequestApprovalRuleContent refuses an update whose `existingRuleContentSha256` is not the digest of the approval rule's currently stored content with the right HTTP status and the right error code, but with the WRONG message: the emulator emits a hash-mismatch sentence that echoes a SHA-256 digest and points the caller at GetPullRequest for 'the SHA-256 of the current approval rule', where AWS answers a single fixed sentence that discloses no hash at all. Fixture pull-request-approval-rule-content-update-and-stale-hash, step task#10.

AWS: Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds InvalidRuleContentSha256Exception to UpdatePullRequestApprovalRuleContent as errorKind client, httpError 400 (defaulted); the shape carries one optional `message` member and the doc string "The SHA-256 hash signature for the rule content is not valid." The model does not fix the wire text, so the exact text is recorded behavior only: the recording grades AWS's message for this error class on THIS operation as
  "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this rule by using GetPullRequest."
That message is ALL fixed text and has NO variable part: the shape's documentation sentence followed by ". You can retrieve the signature for this rule by using GetPullRequest." Neither the supplied digest nor the stored digest appears. The HTTP status (400) and the error code (InvalidRuleContentSha256Exception) are already correct and must not change.

Emulator: the handler compares the supplied digest against the stored rule content's digest correctly and refuses the update with HTTP 400 / InvalidRuleContentSha256Exception, but formats the message as "The SHA-256 hash for the current rule content does not match the hash you provided: <supplied-sha256>. Use GetPullRequest to get the SHA-256 of the current approval rule." — i.e. the wording AWS uses for the sibling TEMPLATE operation, interpolating the request's `existingRuleContentSha256`. In the replayed step that interpolated value was a96a11f4767097a069e7f19d502f4e06ce31bc2e09bb3d18bc17f46c18c2f566, the digest of that run's generated first revision; that digest is a per-run value and is not part of the requirement — what is wrong is that ANY digest is interpolated and that the fixed text differs.

Why: a client relying on AWS's behavior and keyed on AWS's documented wording (an error classifier, a log matcher, a retry predicate that distinguishes a malformed digest from a stale precondition) does not match this refusal even though the status and code are right; the error message is part of the contract. The emulator also discloses a digest AWS deliberately does not put in this message, so a consumer that parses the message for a hash reads a value AWS would never supply here.

Fix: the UpdatePullRequestApprovalRuleContent handler's hash-precondition refusal path — services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_pull_request_approval_rule_content.rs — must attach the fixed sentence above instead of a formatter over the request's digest. NOTE the direction: this is the MIRROR IMAGE of open issue 20261225T050244Z-codecommit-updateapprovalruletemplatecontent-s-invalidrulecontentsha256exception-serves-the-error-shape.md, which asks the TEMPLATE operation (UpdateApprovalRuleTemplateContent) to move the other way, from the doc sentence to a hash-echoing message. The two operations word the same error code differently in AWS and must not be unified onto one shared helper; fixing this one must not regress that one. Open issue 20261029T180833Z-codecommit-updatepullrequestapprovalrulecontent-stub.md (the 501 scaffold issue for this operation) is stale with respect to this step — the operation now answers a real 400 — and the replay did not mark this cluster as owned or stub-blocked by it.

Traces: pull-request-approval-rule-content-update-and-stale-hash#task#10.

## Evidence
Fixture pull-request-approval-rule-content-update-and-stale-hash, step task#10, operation UpdatePullRequestApprovalRuleContent, verdict mismatch, expected_status 400, actual_status 400.

Replay detail:
  $.message: value_mismatch (expected 'The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this rule by using GetPullRequest.', got 'The SHA-256 hash for the current rule content does not match the hash you provided: a96a11f4767097a069e7f19d502f4e06ce31bc2e09bb3d18bc17f46c18c2f566. Use GetPullRequest to get the SHA-256 of the current approval rule.')

Expected (AWS), for an UpdatePullRequestApprovalRuleContent whose existingRuleContentSha256 is not the stored rule content's digest:
  HTTP 400
  code    = InvalidRuleContentSha256Exception
  message = "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this rule by using GetPullRequest."
            fixed text: the entire sentence pair; variable parts: NONE (no digest, no rule name, no pull-request id)

Actual (emulator):
  HTTP 400                                    <- correct
  code    = InvalidRuleContentSha256Exception  <- correct
  message = "The SHA-256 hash for the current rule content does not match the hash you provided: <existingRuleContentSha256>. Use GetPullRequest to get the SHA-256 of the current approval rule."
            fixed text: "The SHA-256 hash for the current rule content does not match the hash you provided: " … ". Use GetPullRequest to get the SHA-256 of the current approval rule."; variable part: the request's existingRuleContentSha256, echoed verbatim (a96a11f4767097a069e7f19d502f4e06ce31bc2e09bb3d18bc17f46c18c2f566 in the replayed run — a per-run digest, not a requirement)

Smithy: UpdatePullRequestApprovalRuleContent (input: pullRequestId required, approvalRuleName required @length 1..100, newRuleContent required @length 1..3000, existingRuleContentSha256 -> RuleContentSha256) binds InvalidRuleContentSha256Exception { errorKind client, httpError 400 (defaulted), doc "The SHA-256 hash signature for the rule content is not valid." }.

Everything else in the fixture matched: the rule was created, the conditional update with the CURRENT hash was accepted and re-hashed, and the stale-hash update left the stored content untouched. Only the refusal's message text diverges. 1214 of 1216 corpus steps passed.

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at its data listener.
2. Create a repository and a pull request on it, then CreatePullRequestApprovalRule(pullRequestId=<id>, approvalRuleName=<name>, approvalRuleContent=<a valid rule document>). Keep the returned approvalRule.ruleContentSha256 as FIRST_SHA.
3. UpdatePullRequestApprovalRuleContent(pullRequestId=<id>, approvalRuleName=<name>, newRuleContent=<a modified document>, existingRuleContentSha256=FIRST_SHA). It succeeds and the rule's ruleContentSha256 becomes a new value.
4. Call UpdatePullRequestApprovalRuleContent again with any valid newRuleContent and the now-stale existingRuleContentSha256=FIRST_SHA.
5. Observe HTTP 400 / InvalidRuleContentSha256Exception whose message is "The SHA-256 hash for the current rule content does not match the hash you provided: FIRST_SHA. Use GetPullRequest to get the SHA-256 of the current approval rule." AWS answers the same status and code with "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this rule by using GetPullRequest."
6. Re-replay fixture pull-request-approval-rule-content-update-and-stale-hash step task#10 to confirm the cause is closed.
