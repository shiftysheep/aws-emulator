Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: macie2.disassociate-member-refused-while-macie-off macie2.list-members-refused-while-macie-off
Issue-Shape-Id: com.amazonaws.macie2#Macie2
Issue-Key: macie2.disassociate-member-refused-while-macie-off|run#5|AssertionError|assert before == _OFF, f"GetMacieSession answered {before!r}, expected {_OFF!r}"
Issue-Key: macie2.list-members-refused-while-macie-off|run#5|AssertionError|assert state == _OFF, f"GetMacieSession answered {state!r}, expected {_OFF!r}"
Issue-Finder-Service: com.amazonaws.macie2#Macie2
Issue-Trace-Services: com.amazonaws.macie2#Macie2
Issue-Commit: 987182b84b8be3f7e0886e9aa39297aa0388ff19

# macie2 session-gate refusal message has a trailing period AWS does not send ("Macie is not enabled." vs "Macie is not enabled") — also breaks DisassociateMember/ListMembers checks

> _Note: this issue was identified against the code base at commit `987182b84b8be3f7e0886e9aa39297aa0388ff19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMacieSession

## Description
ONE cause, in macie2.

Cause 1 of 1: every macie2 operation that refuses a call because the caller's account has no Macie session in the addressed region returns the right HTTP status (403) and the right error code (AccessDeniedException), but a message whose fixed text ends in a full stop AWS does not emit. Failing checks grounded here: macie2.disassociate-member-refused-while-macie-off and macie2.list-members-refused-while-macie-off.

  AWS: Smithy (services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json) models AccessDeniedException with httpError 403 on GetMacieSession (GET /macie), GetMember (GET /members/{id}), DisassociateMember (POST /members/{id}/disassociate) and ListMembers (GET /members); the shape carries a single `message` member and the model pins no wording, so recorded behavior only for the text. The recorded refusal of a session-gated call from an account with Macie off is HTTP 403, code AccessDeniedException, message exactly `Macie is not enabled` — no trailing period. The whole message is fixed text: it interpolates no account id, resource id, name, member name or limit, so there is no request- or state-derived variable part, and the single extra character is the entire divergence.

  Emulator: the same calls answer HTTP 403 / AccessDeniedException with message `Macie is not enabled.` (trailing period). Replay output for both checks: GetMacieSession answered (403, 'AccessDeniedException', 'Macie is not enabled.') where the check's module constant _OFF expects (403, 'AccessDeniedException', 'Macie is not enabled'). The wording comes from one shared constant stringified by every session gate, so DisassociateMember, ListMembers, GetMember, GetAllowList, ListAllowLists and every other gated handler serve the same extra period.

  Why: for this error class the message is the only payload distinguishing the refusal besides status and code, and it is a requirement. A client, SDK error matcher, golden file or assertion suite that compares the refusal message against AWS's never matches; code that keys a "Macie is not enabled, call EnableMacie first" remediation branch off the exact message string falls through to its unknown-error branch against the emulator even though the status and code are correct. Because one constant feeds every gated operation, every session-gated refusal in the service diverges identically, not only the ones these two checks exercise.

  Fix: the shared session-gate refusal text in macie2's state module — the constant the handlers' "no session for this region" branch builds AccessDeniedException from — must render AWS's wording without the trailing period; every handler reusing it then agrees. Wording only: status 403 and code AccessDeniedException are already correct and must not change.

  Traces: macie2.disassociate-member-refused-while-macie-off (assertion at check line 41 on GetMacieSession's refusal triple; its later assertions on DisassociateMember(id=<caller account>), GetMember(id=<caller account>) and the follow-up GetMacieSession compare against the same un-periodded triple and diverge the same way once the first clears) and macie2.list-members-refused-while-macie-off (assertion at check line 36 on the same triple; its later assertions on ListMembers with onlyAssociated=true/false and maxResults=25 compare against the same triple).

Already-open issues, none of which the replay report marks as owning either of these two checks: 20261214T192426Z-macie2-session-gate-accessdeniedexception-message-carries-a-trailing.md is marked OWNED only for macie2.get-member-refused-while-macie-off, and 20261214T062232Z-macie2-session-gate-accessdeniedexception-message-has-a-trailing.md describes the same trailing-period cause, but neither carries the replay key of the two checks filed here, so these failures are still live in the suite and are filed rather than dropped — a fixer may close all three together. 20261209T131901Z-macie2-request-validation-and-deserialization-errors-use-non.md concerns messages produced in the shared pre-handler validation/deserialization pipeline; this message is produced inside the handlers after deserialization and validation succeed, so that fix leaves it unchanged.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 25/29 passed (86.2%); all 4 failures are in macie2 — 1 blocked by an already-filed scaffold stub (TestCustomDataIdentifier), 1 OWNED by 20261214T192426Z-macie2-session-gate-accessdeniedexception-message-carries-a-trailing.md, and the 2 grounded here.

[mismatch] macie2.disassociate-member-refused-while-macie-off, check_macie2_disassociate_member_refused_while_macie_off.py line 41:
  AssertionError: GetMacieSession answered (403, 'AccessDeniedException', 'Macie is not enabled.'), expected (403, 'AccessDeniedException', 'Macie is not enabled')

[mismatch] macie2.list-members-refused-while-macie-off, check_macie2_list_members_refused_while_macie_off.py line 36:
  AssertionError: GetMacieSession answered (403, 'AccessDeniedException', 'Macie is not enabled.'), expected (403, 'AccessDeniedException', 'Macie is not enabled')

Both checks declare the same module constant _OFF = (403, "AccessDeniedException", "Macie is not enabled"). Status and code match exactly; only the message differs, by the trailing '.'. Each check's earlier invitation read (ListInvitations / ListInvitations(maxResults=1)) answered correctly, so the divergence is isolated to the session-gate refusal text.

Code evidence: services/service-com-amazonaws-macie2-macie2/src/state.rs:207-210 — `pub const MACIE_NOT_ENABLED_MESSAGE: &str = "Macie is not enabled.";`, documented as "How a reporting operation states that this account has no Macie session in the region the request addressed". The session-gated handlers build their AccessDeniedException message from that one constant.

Model evidence: AccessDeniedException is a modeled error with httpError 403 on GetMacieSession, GetMember, DisassociateMember and ListMembers, and its only member is `message`; the model fixes no text, so the recorded refusal is the authority for the wording.

## Steps to Reproduce
1. Boot the emulator from this checkout with no Macie session enabled for the caller's account/region (the default state — do not call EnableMacie).
2. Call GetMacieSession (GET /macie). Expect HTTP 403, Error.Code 'AccessDeniedException', Error.Message exactly 'Macie is not enabled'; observe 'Macie is not enabled.' with a trailing period.
3. Call DisassociateMember with the caller's own 12-digit account id (POST /members/<account>/disassociate). Expect the same triple (403, AccessDeniedException, 'Macie is not enabled'); observe the trailing period again.
4. Call ListMembers (GET /members, with onlyAssociated=true, onlyAssociated=false, and maxResults=25). Expect the same triple each time; observe the trailing period.
5. Replay macie2.disassociate-member-refused-while-macie-off and macie2.list-members-refused-while-macie-off: both must pass once the gate message drops the trailing period, with status 403 and code AccessDeniedException unchanged.
