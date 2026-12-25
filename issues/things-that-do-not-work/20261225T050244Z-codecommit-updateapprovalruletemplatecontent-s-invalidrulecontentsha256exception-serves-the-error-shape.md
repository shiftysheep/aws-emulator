Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.approval-rule-template-update-with-a-stale-content-hash-rejected
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.approval-rule-template-update-with-a-stale-content-hash-rejected|run#15|AssertionError|assert got == want, f"an edit with the replaced content's hash answered {got!r}, want {want!r}"
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: ebc424dc05713af4c6341e62d3533902329a9c21

# codecommit: UpdateApprovalRuleTemplateContent's InvalidRuleContentSha256Exception serves the error shape's documentation sentence instead of AWS's hash-mismatch message

> _Note: this issue was identified against the code base at commit `ebc424dc05713af4c6341e62d3533902329a9c21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApprovalRuleTemplateContent

## Description
Cause 1 of 1: when UpdateApprovalRuleTemplateContent is called with an `existingRuleContentSha256` that is not the signature of the content currently stored (a stale digest left over from an earlier revision, the digest of another document, or any non-matching hex string), the refusal's error code and HTTP status are right but its MESSAGE is the emulator's own text — the Smithy shape's one-line documentation sentence plus a pointer to GetApprovalRuleTemplate — where AWS states the precondition failure and echoes the hash the caller supplied. Failing check: codecommit.approval-rule-template-update-with-a-stale-content-hash-rejected.

AWS: Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json) binds InvalidRuleContentSha256Exception to UpdateApprovalRuleTemplateContent as errorKind client, httpError 400 (defaulted), with one optional `message` member; the shape's own doc string is "The SHA-256 hash signature for the rule content is not valid." That doc string is the API reference's summary of the error CLASS, not the wire message. The model does not fix the wire text, so the text itself is recorded behavior only: the recording grades AWS's message for this class as
  "The SHA-256 hash for the current rule content does not match the hash you provided: <existingRuleContentSha256>. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
Fixed text: the head "The SHA-256 hash for the current rule content does not match the hash you provided: " and the tail ". Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule." Variable part: exactly ONE — the `existingRuleContentSha256` value taken verbatim from the request (the check's value is the digest of a per-run generated template's first revision and is NOT part of the template; do not hard-code the 6eeb2c27… digest that appears in the replay output). The hash currently STORED is not disclosed by the message. The HTTP status (400) and the error code (InvalidRuleContentSha256Exception) are already correct and must not change.

Emulator: the handler compares the supplied digest against the stored content's digest correctly and refuses the update (and correctly leaves the stored content untouched), but constructs the exception with the module-level constant RULE_CONTENT_SHA256_MISMATCH_MESSAGE = "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate." — the shape documentation sentence with an emulator-authored second sentence appended, naming no hash at all.

Why: a client relying on AWS's behavior cannot tell a precondition failure from a malformed-digest rejection, and gets no echo of the digest it sent, so a tool reconciling several template revisions (or retrying a conditional update) cannot report which stale hash it held. Any assertion, log matcher or error classifier keyed on AWS's documented wording fails even though the code and status are right; the error message is part of the contract.

Fix: belongs in the UpdateApprovalRuleTemplateContent handler's hash-precondition refusal path — the message constant must be replaced by a formatter over the request's `existingRuleContentSha256`. The handler's own doc comment argues this sentence is worded per-operation rather than in crate::state because it names this resource's read; that reasoning stands, only the sentence is wrong. If the sibling UpdatePullRequestApprovalRuleContent words the same code from the same shape-doc default, that default-to-shape-doc pattern is the shared site. Note: open issue 20261221T115413Z-codecommit-approval-rule-and-approval-state-operations-word.md covers PullRequestDoesNotExistException wording across the approval-rule operations and 20261220T201428Z-codecommit-updatepullrequestapprovalrulecontent-s-approvalruledoesnotexistexception-carries-the-smithy-shape.md covers ApprovalRuleDoesNotExistException on the pull-request sibling; neither covers InvalidRuleContentSha256Exception on the TEMPLATE operation, and the replay did not mark this check as owned.

Traces: codecommit.approval-rule-template-update-with-a-stale-content-hash-rejected (assertion at check line 93). Source site: services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_approval_rule_template_content.rs lines 107-109 (the constant) and line 280 (where it is attached to the exception).

## Evidence
Check codecommit.approval-rule-template-update-with-a-stale-content-hash-rejected, [mismatch]:
  File "check_codecommit_approval_rule_template_update_with_a_stale_content_hash_rejected.py", line 93, in run
    assert got == want, f"an edit with the replaced content's hash answered {got!r}, want {want!r}"
  AssertionError: an edit with the replaced content's hash answered ('InvalidRuleContentSha256Exception', 'The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate.'), want ('InvalidRuleContentSha256Exception', 'The SHA-256 hash for the current rule content does not match the hash you provided: <supplied-sha256>. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule.')

Expected (AWS), for a request whose existingRuleContentSha256 = <supplied-sha256> is not the stored content's digest:
  HTTP 400
  code    = InvalidRuleContentSha256Exception
  message = "The SHA-256 hash for the current rule content does not match the hash you provided: <supplied-sha256>. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
            fixed text: "The SHA-256 hash for the current rule content does not match the hash you provided: " … ". Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
            variable part: <supplied-sha256>, echoed verbatim from the request (in the replayed run it happens to be 6eeb2c27c08d552d7b1388b2e601689eda1d1d978424f3cf3dc7442cf5d802f1, the digest of that run's generated first revision — a per-run value, not a requirement)

Actual (emulator):
  HTTP 400                                   <- correct
  code    = InvalidRuleContentSha256Exception <- correct
  message = "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate."
            sentence 1 is the Smithy shape's doc string verbatim; sentence 2 is emulator-authored; the supplied hash never appears

Smithy: InvalidRuleContentSha256Exception { errorKind client, httpError 400 (defaulted), member message -> Message, doc "The SHA-256 hash signature for the rule content is not valid." }, bound as an error of UpdateApprovalRuleTemplateContent (input: approvalRuleTemplateName required @length 1..100, newRuleContent required @length 1..3000, existingRuleContentSha256 -> RuleContentSha256).

Everything else in the check matched AWS: CreateApprovalRuleTemplate stored the content canonicalized (compacted) with ruleContentSha256 equal to its SHA-256, the first conditional update with the current hash succeeded and re-hashed, the refused update changed nothing (GetApprovalRuleTemplate still held the second revision and its hash), and a repeat of the same edit with the CURRENT hash was accepted.

Source: services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/update_approval_rule_template_content.rs
  107  const RULE_CONTENT_SHA256_MISMATCH_MESSAGE: &str =
  108      "The SHA-256 hash signature for the rule content is not valid. You can retrieve the \
  109       signature for this template by using GetApprovalRuleTemplate.";
  …
  280                          message: Some(RULE_CONTENT_SHA256_MISMATCH_MESSAGE.to_string()),
The constant takes no argument, which is why the supplied digest can never appear in the message.

## Steps to Reproduce
1. Boot the emulator and point a codecommit client at its data listener.
2. CreateApprovalRuleTemplate(approvalRuleTemplateName=<name>, approvalRuleTemplateContent=<a valid rule document, e.g. {"Version":"2018-11-08","DestinationReferences":["refs/heads/main"],"Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":1}]}>). Keep the returned ruleContentSha256 as FIRST_SHA.
3. UpdateApprovalRuleTemplateContent(approvalRuleTemplateName=<name>, newRuleContent=<the same document with NumberOfApprovalsNeeded 2>, existingRuleContentSha256=FIRST_SHA). It succeeds and the template's ruleContentSha256 becomes a new value.
4. Call UpdateApprovalRuleTemplateContent again with any valid newRuleContent and the now-stale existingRuleContentSha256=FIRST_SHA.
5. Observe HTTP 400 / InvalidRuleContentSha256Exception with message "The SHA-256 hash signature for the rule content is not valid. You can retrieve the signature for this template by using GetApprovalRuleTemplate.". AWS answers the same status and code with "The SHA-256 hash for the current rule content does not match the hash you provided: FIRST_SHA. Use GetApprovalRuleTemplate to get the SHA-256 of the current approval rule."
6. Re-replay check codecommit.approval-rule-template-update-with-a-stale-content-hash-rejected to confirm the cause is closed.
