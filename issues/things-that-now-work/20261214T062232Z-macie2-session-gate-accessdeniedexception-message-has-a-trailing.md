Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.macie2#Macie2
Issue-Commit: d3c31432d563cc9e35b6867851267412f678e2c1

# macie2 session-gate AccessDeniedException message has a trailing period AWS does not send ("Macie is not enabled." vs "Macie is not enabled")

> _Note: this issue was identified against the code base at commit `d3c31432d563cc9e35b6867851267412f678e2c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMacieSession

## Description
ONE cause, in macie2.

Cause 1 of 1: every macie2 operation that refuses a call because the account has no Macie session in the addressed region answers the right status (HTTP 403) and the right code (AccessDeniedException), but a message whose fixed text ends in a period AWS does not emit. Failing check: macie2.get-member-refused-while-macie-off.

  AWS: Smithy: GetMacieSession GET /macie (and GetMember GET /members/{id}, DisassociateMember, and every other session-gated operation) models AccessDeniedException with httpError 403 and a single member `message`; the model does not fix the wording, so recorded behavior only for the text. The recorded refusal of a session-gated call made by an account with Macie off is HTTP 403, code AccessDeniedException, message exactly `Macie is not enabled` — no trailing period. The whole message is fixed text: it names no resource, id, account or value, so there is no request- or state-derived variable part at all, which is precisely why the one character of difference is the entire divergence.

  Emulator: the same calls answer HTTP 403 / AccessDeniedException with message `Macie is not enabled.` (trailing full stop). The text comes from one shared constant, `MACIE_NOT_ENABLED_MESSAGE` in crate::state, which every session gate stringifies into the exception's `message` member, so the extra period is served uniformly by GetMacieSession, GetMember, DisassociateMember, GetAllowList, ListAllowLists, DeleteAllowList, ListAutomatedDiscoveryAccounts and every other gated handler.

  Why: the message is a requirement of the error class, and for this error it is the ONLY distinguishing payload besides the status and code. A client, SDK error-matcher, golden file or test suite that compares the refusal message with what AWS sends never matches; code that keys the "Macie not enabled, enable it first" remediation path off the exact message string takes the fallback/unknown branch against the emulator even though the status and code are right. Because one constant feeds every gated operation, every session-gated refusal in the service is wrong in the same way, not just the one the check exercised.

  Fix: the shared session-gate refusal text in macie2's state module (the constant the handlers' `state.session(&region).is_none()` branch builds AccessDeniedException from) — the gate's message must render AWS's wording without the trailing period, and every handler that reuses that constant then agrees with AWS. This is a wording-only change: status 403 and code AccessDeniedException are already correct.

  Traces: macie2.get-member-refused-while-macie-off (assertion on GetMacieSession's refusal triple; the same check's later assertions on GetMember and on the post-read session read compare against the same un-periodded text).

Related open issues, neither of which covers this cause: 20261211T113206Z-macie2-never-validates-http-bound-request-members-malformed.md quotes `Macie is not enabled.` as the OBSERVED emulator message but its four causes are all about the wrong status and code (403 AccessDeniedException where AWS sends 400 ValidationException) for malformed HTTP-bound members — it never asserts the gate message itself is wrong, and fixing validation ordering leaves this text unchanged for the calls that legitimately are session-refused. 20261209T131901Z-macie2-request-validation-and-deserialization-errors-use-non.md is about the wording of validation/deserialization messages produced in the shared pre-handler pipeline (SearchResources, TagResource, BatchGetCustomDataIdentifiers); this message is produced inside the handlers, after deserialization and validation succeed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 21/29 passed; all 8 failures in macie2, of which 3 are already-filed scaffold stubs (ListInvitations x2, TestCustomDataIdentifier) and 4 are owned by 20261211T113206Z-macie2-never-validates-http-bound-request-members-malformed.md. This is the one remaining failure.

[mismatch] macie2.get-member-refused-while-macie-off, check_macie2_get_member_refused_while_macie_off.py line 47:
  AssertionError: GetMacieSession answered (403, 'AccessDeniedException', 'Macie is not enabled.'), expected (403, 'AccessDeniedException', 'Macie is not enabled')

The check's expected triple is the module constant _OFF = (403, "AccessDeniedException", "Macie is not enabled"); status and code match exactly, only the message text differs, by the trailing '.'. The same check compares GetMember(id=<caller account>) and the follow-up GetMacieSession against that identical triple, so the same divergence recurs on each of them once the first assertion is cleared. The sibling check macie2.disassociate-member-refused-while-macie-off declares the same _OFF triple and would hit the same mismatch; it is not grounded here because it errors earlier on the already-filed ListInvitations stub.

Code evidence: services/service-com-amazonaws-macie2-macie2/src/state.rs:206 — `pub const MACIE_NOT_ENABLED_MESSAGE: &str = "Macie is not enabled.";` (documented as "How a reporting operation states that this account has no Macie session in the region the request addressed"). services/service-com-amazonaws-macie2-macie2/src/ops/get_member.rs:185-192 — the handler's first act is `if state.session(&region).is_none()` returning `AccessDeniedException { message: Some(crate::state::MACIE_NOT_ENABLED_MESSAGE.to_string()) }`; get_allow_list.rs, list_allow_lists.rs and delete_allow_list.rs build the same refusal from the same constant.

Model evidence (services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json): AccessDeniedException is declared with httpError 403 and a single `message` member; it is a modeled error of GetMacieSession, GetMember and DisassociateMember. The model pins no message text, so the recorded refusal is the authority for the wording.

## Steps to Reproduce
1. Boot the emulator from this checkout with no Macie session enabled for the caller's account/region (the default state — do not call EnableMacie).
2. Call GetMacieSession (GET /macie). Expect HTTP 403, Error.Code 'AccessDeniedException', Error.Message exactly 'Macie is not enabled'; observe Error.Message 'Macie is not enabled.' with a trailing period.
3. Call GetMember with the caller's own 12-digit account id (GET /members/<account>). Expect the same triple (403, AccessDeniedException, 'Macie is not enabled'); observe the trailing period again.
4. Repeat with any other session-gated operation (DisassociateMember, GetAllowList, ListAllowLists) to confirm the wording is served from one shared constant and diverges identically everywhere.
5. Replay the behavioral suite: macie2.get-member-refused-while-macie-off must pass once the gate message drops the trailing period; status 403 and code AccessDeniedException must be left unchanged.
