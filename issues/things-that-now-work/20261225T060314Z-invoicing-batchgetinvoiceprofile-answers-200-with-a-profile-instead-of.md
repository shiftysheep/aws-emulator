Issue-Source: trace-sweep-divergence
Issue-Trace: invoicing-batch-get-invoice-profile
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: invoicing-batch-get-invoice-profile
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|$.__type
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|$.message
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: 8cd969963e32627140c9795cba5500d5a02d4d4f

# BatchGetInvoiceProfile answers 200 with a profile instead of refusing the caller's own account 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `8cd969963e32627140c9795cba5500d5a02d4d4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
Cause 1 of 1: BatchGetInvoiceProfile treats the account the request is SIGNED FOR as unconditionally readable, so a request naming only that account is answered HTTP 200 with a synthesized InvoiceProfile instead of being refused HTTP 403 AccessDeniedException.

AWS: the operation is documented "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization" (Smithy: BatchGetInvoiceProfile, input BatchGetInvoiceProfileRequest {AccountIds @required, AccountIdList @length(1..1000)}, output BatchGetInvoiceProfileResponse {Profiles: ProfileList}, errors AccessDeniedException/InternalServerException/ResourceNotFoundException/ThrottlingException/ValidationException; @readonly). The access refusal is modelled: Smithy AccessDeniedException, httpError 403, awsQueryError code InvoicingAccessDenied, members message (BasicString @length 0..1024, @pattern ^[\s\S]*$) and resourceName (InvoiceUnitArnString @length 1..256), doc "You don't have sufficient access to perform this action." The requester of this fixture is the management account, and a management account is NOT one of its own organization's LINKED accounts, so an invoice profile is not owed for it and the request is refused WHOLE — no profile is reported for any requested account. The recorded response for this step is HTTP 403 with __type = "AccessDeniedException" and message = "Account <requesterAccountId> is not authorized to access resources for account <refusedAccountId>". In that message the FIXED text is "Account " and " is not authorized to access resources for account "; the two VARIABLE parts are account ids taken from the request and the caller identity — the first is the account the caller authenticates as, the second is the first id in AccountIds (in request order) the requester may not be answered about. Both render as the same 12-digit id in this particular recording only because the refused account IS the caller's own; neither literal value is part of the requirement. resourceName is correctly ABSENT, since the model types it as an invoice-unit ARN, not an account id.

Emulator: the step is answered HTTP 200 carrying a Profiles list, with no error document at all — $.__type missing (expected 'AccessDeniedException', got None) and $.message missing (expected the sentence above, got None). The readable-account set the handler consults injects the caller's own account unconditionally, so the modelled 403 branch is never reached for a self-read: ComAmazonawsInvoicingInvoicingState::accounts_the_requester_may_read seeds the set with ::engine::emulator_account_id() before adding the linked accounts of stored invoice units (services/service-com-amazonaws-invoicing-invoicing/src/state.rs:633-648, insertion at line 638), and the handler refuses only ids ABSENT from that set (services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs:192-201). The in-repo doc comments assert the self-read is "readable of its own accord" with "no stored configuration required" (state.rs:597-616, batch_get_invoice_profile.rs:16-19); the recorded fixture contradicts that.

Why: a client relying on AWS's behavior gets a silent authorization bypass in the worst direction — the emulator GRANTS access where AWS DENIES it. Error handling, permission probes, and any logic that discovers which accounts it may read by trying them never take the AccessDeniedException branch; a test that asserts the denial passes vacuously, and the client observes a fabricated InvoiceProfile (AccountId only, every descriptive member absent) for an account AWS would not answer for at all.

Fix: the operation's authorization decision — the readable-account set in the service state (accounts_the_requester_may_read) and the refusal branch in the BatchGetInvoiceProfile handler. Membership must be derived from the organization's linked accounts only (an invoice unit's InvoiceReceiver and an invoice-unit rule's LinkedAccounts), with the requester's own account NOT injected; the refusal must reject the request whole with 403 and report no profiles. The message builder (crate::state::not_authorized_for_account, invoked at batch_get_invoice_profile.rs:198) already renders the recorded template from the requester identity plus the offending account id, and already leaves resourceName absent — only the set that decides WHEN it is reached is wrong. Note this divergence has flipped direction repeatedly across resolved issues (most recently 20261221T151220Z-invoicing-batchgetinvoiceprofile-refuses-the-caller-s-own-linked-account.md and 20261108T050356Z-invoicing-batchgetinvoiceprofile-answers-the-requester-s-own-account-instead.md, both now in the resolved folder and so covering nothing); the fix must be driven by the recorded fixture, which refuses the self-read, not by the doc comment asserting the opposite.

Traces: invoicing-batch-get-invoice-profile#task#1 (expected 403 AccessDeniedException, got 200 with Profiles).

## Evidence
Fixture invoicing-batch-get-invoice-profile, step task#1, operation BatchGetInvoiceProfile (service invoicing), verdict mismatch, divergence_key service=invoicing|BatchGetInvoiceProfile|status=403->200|keys=$.__type,$.message,status:

  status: expected 403, got 200
  $.__type: missing (expected 'AccessDeniedException', got None)
  $.message: missing (expected 'Account 000000000000 is not authorized to access resources for account 000000000000', got None)

Expected (recorded AWS response): HTTP 403, error code AccessDeniedException, message "Account {requesterAccountId} is not authorized to access resources for account {refusedAccountId}" — fixed text exactly as quoted, both ids substituted from the caller identity and from AccountIds; no Profiles member.
Actual (emulator): HTTP 200 with a Profiles array and no __type/message members.

Replay summary for this run: trace_set simparity-wire-aws-v1, 46 steps total, 44 passed, 2 mismatched, score 95.7%; this cluster affects 1 step (invoicing-batch-get-invoice-profile#task#1). stub_path empty and owned_by empty — no open issue carries this replay key (the only OPEN invoicing issue is 20261109T113852Z-invoicing-listinvoicesummaries-refuses-a-filtered-query-with-validationexception-instead.md, which owns the other divergence in this run; every BatchGetInvoiceProfile issue in the repo is in the RESOLVED folder).

Model evidence (smithy_query on services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json): BatchGetInvoiceProfile declares AccessDeniedException with httpError 403 / awsQueryError InvoicingAccessDenied; AccessDeniedException members are message (@length 0..1024) and resourceName (InvoiceUnitArnString, @length 1..256) — an account id is not an invoice-unit ARN, so resourceName stays absent.

Code evidence:
- services/service-com-amazonaws-invoicing-invoicing/src/state.rs:633-648 — accounts_the_requester_may_read() inserts ::engine::emulator_account_id() (line 638) into the set before adding linked accounts, so the caller's own account is always considered readable.
- services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs:192-201 — the 403 branch fires only for an account MISSING from that set, so it is skipped for the caller's own account and the handler falls through to the Ok(..) profile list at lines 203-210.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay wire fixture invoicing-batch-get-invoice-profile, step task#1 — a BatchGetInvoiceProfile call whose AccountIds names only the account the emulator authenticates the caller as.
3. Observe HTTP 200 and a Profiles list containing a profile whose AccountId is that account, with no __type or message member.
4. Compare with the recorded AWS response for that step: HTTP 403, __type AccessDeniedException, message "Account {requesterAccountId} is not authorized to access resources for account {refusedAccountId}", and no profiles.
5. Equivalently, with no invoice unit in state linking that account (neither as InvoiceReceiver nor in a rule's LinkedAccounts), call BatchGetInvoiceProfile with AccountIds = [<the caller's own 12-digit account id>]: AWS refuses the whole request 403, the emulator answers 200.
