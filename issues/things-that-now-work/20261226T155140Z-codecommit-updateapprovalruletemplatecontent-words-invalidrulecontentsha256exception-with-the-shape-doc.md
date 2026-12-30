Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-approval-rule-template-lifecycle-and-batch-association
Issue-Step: task#20
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-approval-rule-template-lifecycle-and-batch-association
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|UpdateApprovalRuleTemplateContent|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9

# CodeCommit UpdateApprovalRuleTemplateContent words InvalidRuleContentSha256Exception with the shape doc sentence instead of AWS's hash-mismatch message

> _Note: this issue was identified against the code base at commit `8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApprovalRuleTemplateContent

## Description
Cause 1 of 1 (fixture codecommit-approval-rule-template-lifecycle-and-batch-association, step task#20): when UpdateApprovalRuleTemplateContent is called with an existingRuleContentSha256 that is not the digest of the template's currently stored content (a stale digest from an earlier revision, the digest of a different document, or any non-matching 64-char hex string), the emulator refuses with the right HTTP status and the right error code but the WRONG message: it serves the Smithy error shape's one-line documentation sentence plus an emulator-authored pointer sentence, and never echoes the digest the caller supplied.

AWS: Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds InvalidRuleContentSha256Exception to UpdateApprovalRuleTemplateContent as errorKind client, httpError 400 (defaulted), carrying one optional `message` member; the shape's own doc string is "The SHA-256 hash signature for the rule content is not valid." — the API reference's summary of the error CLASS, not the wire text. Input: approvalRuleTemplateName (required, @length 1..100), newRuleContent (required, @length 1..3000), existingRuleContentSha256 -> RuleContentSha256. The model does not fix the wire message, so the message is recorded behavior only; the recorded response for this class is HTTP 400, __type InvalidRuleContentSha256Exception, message:
  "The SHA-256 hash for the current rule content does not match the hash you provided: <existingRuleContentSha256>. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
Fixed text: the head "The SHA-256 hash for the current rule content does not match the hash you provided: " and the tail ". Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule." Variable part: exactly one — the existingRuleContentSha256 value echoed verbatim from the REQUEST (in this replay it happens to be the all-zero digest the step sent; that literal is the request's value, not part of the template). The hash currently stored is NOT disclosed by the message. Status 400 and code InvalidRuleContentSha256Exception are already correct and must not change.

Emulator: the precondition check itself behaves (the update is refused and the stored content is left untouched), but the exception is built from a fixed module constant, so the response body's $.message is "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate." — sentence 1 is the shape's doc string verbatim, sentence 2 is emulator-authored, and the supplied hash appears nowhere. The constant takes no argument, which is why no request value can ever reach the message.

Why: a client relying on AWS's behavior cannot distinguish a conditional-update precondition failure (the content moved under it) from a malformed/invalid digest rejection, and gets no echo of the digest it sent, so a tool reconciling several template revisions or retrying a conditional update cannot report or re-read which stale hash it held. Any error classifier, log matcher or assertion keyed on AWS's wording fails even though the status and code are right; the error message is part of the contract.

Fix: belongs in the UpdateApprovalRuleTemplateContent handler's hash-precondition refusal path (services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_approval_rule_template_content.rs) — the fixed message constant must become a formatter over the request's existingRuleContentSha256. If the sibling UpdatePullRequestApprovalRuleContent defaults the same code to the same shape-doc sentence, that default-to-shape-doc pattern is the shared site.

Related open issues (neither covers this replay step, which the report did not mark owned): 20261225T050244Z-codecommit-updateapprovalruletemplatecontent-s-invalidrulecontentsha256exception-serves-the-error-shape.md records the same wording defect from the BEHAVIORAL corpus and carries no wire replay key, so this wire step is un-gated by it; 20261221T115413Z-codecommit-approval-rule-and-approval-state-operations-word.md covers PullRequestDoesNotExistException wording only.

Traces: codecommit-approval-rule-template-lifecycle-and-batch-association#task#20.

## Evidence
Replay of fixture codecommit-approval-rule-template-lifecycle-and-batch-association, step task#20, operation UpdateApprovalRuleTemplateContent, verdict mismatch (expected status 400, actual status 400):
  $.message: value_mismatch

Expected (AWS), for a request whose existingRuleContentSha256 is not the stored content's digest:
  HTTP 400
  $.__type  = InvalidRuleContentSha256Exception
  $.message = "The SHA-256 hash for the current rule content does not match the hash you provided: <supplied-sha256>. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
              fixed text: "The SHA-256 hash for the current rule content does not match the hash you provided: " ... ". Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
              variable: <supplied-sha256>, echoed verbatim from the request (the replayed step sent 0000000000000000000000000000000000000000000000000000000000000000 — a value of that request, not a requirement)

Actual (emulator):
  HTTP 400                                    <- correct
  $.__type  = InvalidRuleContentSha256Exception <- correct
  $.message = "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate."
              sentence 1 = the Smithy shape's doc string verbatim; sentence 2 = emulator-authored; the supplied digest never appears

Smithy: UpdateApprovalRuleTemplateContent errors include InvalidRuleContentSha256Exception { errorKind client, httpError 400 (defaulted), member message }, doc "The SHA-256 hash signature for the rule content is not valid."

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at its data listener.
2. CreateApprovalRuleTemplate(approvalRuleTemplateName=<name>, approvalRuleTemplateContent=<a valid rule document>).
3. Call UpdateApprovalRuleTemplateContent(approvalRuleTemplateName=<name>, newRuleContent=<any valid document>, existingRuleContentSha256=<any 64-char hex digest that is not the stored content's digest, e.g. all zeros>).
4. Observe HTTP 400 / InvalidRuleContentSha256Exception whose message is "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate." AWS answers the same status and code with "The SHA-256 hash for the current rule content does not match the hash you provided: <the digest just sent>. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
5. Re-replay fixture codecommit-approval-rule-template-lifecycle-and-batch-association step task#20 to confirm the cause is closed.
