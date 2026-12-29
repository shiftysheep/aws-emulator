Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.batch-get-invoice-profile-unlinked-account-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|AccessDeniedException
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: 52c15b92ccaa9636a45a8b31f29775b430d8a46c

# BatchGetInvoiceProfile refuses the caller's own account with AccessDeniedException instead of returning its profile

> _Note: this issue was identified against the code base at commit `52c15b92ccaa9636a45a8b31f29775b430d8a46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
Cause 1 of 1: BatchGetInvoiceProfile denies access to the requesting account's OWN account id. Failing check: invoicing.batch-get-invoice-profile-unlinked-account-rejected.

AWS: Smithy (services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json): BatchGetInvoiceProfile takes AccountIds (AccountIdList, required, @length 1..1000) and returns Profiles (ProfileList); modeled errors AccessDeniedException (HTTP 403), InternalServerException (500), ResourceNotFoundException (404), ThrottlingException (429), ValidationException (400). The operation is documented "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization." A request naming ONLY the caller's own account id (the account the request is signed for, as returned by sts:GetCallerIdentity) is answered 200 with a Profiles entry whose AccountId is that account — the caller is always entitled to its own invoice profile. AccessDeniedException is owed only for an account id that is NOT in the caller's organization, and its message is "Account <caller-account-id> is not authorized to access resources for account <requested-account-id>" — fixed text "Account ", " is not authorized to access resources for account "; the two variable parts are the caller's own account id (from the signing identity) and the refused account id taken from the request's AccountIds.

Emulator: BatchGetInvoiceProfile(AccountIds=[<caller account id>]) is refused with HTTP 403 AccessDeniedException and the message "Account <caller account id> is not authorized to access resources for account <caller account id>" — the caller is reported as unauthorized for ITSELF. The handler gates every requested id on a readable set computed solely from stored invoice-unit configurations (invoice_receiver plus each retained rule's linked_accounts); with no invoice unit created, that set is EMPTY, so even the caller's own id is treated as an account outside the organization and the request is refused whole. Because the first call already fails, the genuine unlinked-account refusal in the same check (AccountIds=[own, 111111111111]) is never reached or verified.

Why: a client cannot read its own invoice profile at all — the most basic use of the operation. Any caller that has not first created an invoice unit naming its own account gets a 403 for a request AWS answers 200, so profile lookups, billing dashboards and "is invoicing configured for me" probes all fail closed. Worse, the 403 message states the caller is unauthorized for its own account, which a client can only read as a credentials/permissions problem and will retry or escalate rather than handle.

Fix: the authorization predicate behind this operation's handler and the state it reads — services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs (the readable-set check) together with ComAmazonawsInvoicingInvoicingState::accounts_the_requester_may_read in services/service-com-amazonaws-invoicing-invoicing/src/state.rs, which must treat the account the request is signed for as always readable, independent of stored invoice-unit configurations, while continuing to refuse ids outside the organization with the existing not_authorized_for_account message.

Traces: invoicing.batch-get-invoice-profile-unlinked-account-rejected (the check asserts a profile is returned for the caller's own account, then asserts AccessDeniedException with the message naming the unlinked id; it errors out on the first, own-account call).

## Evidence
Check invoicing.batch-get-invoice-profile-unlinked-account-rejected.

Step 1 — account_id = sts.get_caller_identity()["Account"]; invoicing.batch_get_invoice_profile(AccountIds=[account_id]).
  Expected (AWS): HTTP 200, {"Profiles": [{"AccountId": "<account_id>", ...}]} — a profile for the caller's own account.
  Actual (emulator): HTTP 403 AccessDeniedException, message "Account 000000000000 is not authorized to access resources for account 000000000000" (uncaught botocore.errorfactory.AccessDeniedException in the check, because this call was expected to succeed). Note both account ids in the message are the SAME account — the caller refused for itself. The literal 000000000000 is this environment's caller account id, not part of the requirement.

Step 2 — invoicing.batch_get_invoice_profile(AccountIds=[account_id, "111111111111"]).
  Expected (AWS): HTTP 403 AccessDeniedException, message "Account <account_id> is not authorized to access resources for account 111111111111" (fixed text as quoted; the two ids are the caller's identity and the request's unlinked AccountIds entry).
  Actual (emulator): unreached — step 1 already failed.

Handler evidence: services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs refuses any requested id absent from store.accounts_the_requester_may_read(); services/service-com-amazonaws-invoicing-invoicing/src/state.rs builds that set only from live invoice units' invoice_receiver and rule.linked_accounts and documents "the identity a request is signed for adds no account of its own", so the set is empty on a fresh emulator.

## Steps to Reproduce
1. Boot the emulator with the invoicing service mounted, creating no invoice units.
2. account_id = sts.get_caller_identity()["Account"].
3. invoicing.batch_get_invoice_profile(AccountIds=[account_id]).
4. Observe HTTP 403 AccessDeniedException "Account <account_id> is not authorized to access resources for account <account_id>" instead of HTTP 200 with a Profiles entry whose AccountId == account_id.
5. (Blocked today) invoicing.batch_get_invoice_profile(AccountIds=[account_id, "111111111111"]) should be the only call refused, with AccessDeniedException "Account <account_id> is not authorized to access resources for account 111111111111".
