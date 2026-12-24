Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: a300ef96aa28f0cbaf64c47d5d3873e9358b77b5

# The account-membership decision sequence and its store-derived answer are written out twice, once per association handler, against the crate's own one-home convention for a sibling pair

_Filed: 2026-12-24T10:21:05Z_
_Operation: DisassociateAccounts | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a300ef96aa28f0cbaf64c47d5d3873e9358b77b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AssociateAccounts` and `DisassociateAccounts` are this crate's one pair of sibling operations that act on the SAME fact (an account's organization rule mode) under the same rules, and they are the only such pair with no shared home. Every other pair in this crate has one: the two event listings share `state/event_selection.rs`, the two recommended-action listings share `state/recommended_action_selection.rs`, the two preview listings share `state/preview_fingerprint.rs`, the two event mutations share `state/replayed_event.rs`, and the four rule mutations share `revision_violation` — each introduced, by the modules' own words, "so the two operations cannot drift apart over it".

What is still written twice for the association pair is not the generated scaffolding but two decisions:

1. WHERE the organization-enrollment-configuration refusal sits relative to the client-token ledger. Both handlers place it inside the `TokenOutcome::Fresh` arm and both restate the same ~20-line justification in prose. This is exactly the rule two separate fixed issues had to correct separately — `20261208T045527Z-...-disassociateaccounts-wrong-behavior.md` and `20261208T164554Z-...-associateaccounts-wrong-behavior--r4.md` — one per copy, which is the drift the one-home convention exists to prevent.

2. HOW the answer is derived from the store. Both handlers recompute `accountIds` by filtering `requested` on `guard.is_associated(..)`, differing only by a leading `!`. The polarity is the only real difference between the two response projections, yet it is expressed by two independent four-line expressions rather than one.

The surrounding sequence is identical line for line as well: `account_ids_violation` -> `distinct_account_ids` -> `ObservedOrganization::observe` -> `request_fingerprint` with the same normalisation closure -> lock -> `opt_in_required` -> `classify_token` -> the configured-account refusal -> the per-account write -> `record_token` -> the store-derived answer with `errors: Some(Vec::new())`.

The fix is the shape this crate already uses for a shared decision whose refusal each handler words itself (`page_entry_cursor` returning `PageEntryRefusal`, which each paginated handler maps into its own error enum): one `state::` home that performs the sequence and returns either the reported account ids or a refusal discriminant, with each handler mapping that discriminant into its own modelled error. Every response body and every existing test stays byte-identical.

## Evidence

The crate's stated convention for a sibling pair, services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state.rs:47-50 and :54-57:
  "// The selection over the automation-event store both event operations report\n// over, and the refusal that guards it: one concern, so one file — and one home,\n// so the two operations cannot drift apart over it."
  "// The selection over the recommended-action store both retrieval listings\n// report over, and the refusal that guards it: one concern, so one file — and\n// one home, so the two operations cannot drift apart over it."
and src/state/replayed_event.rs:14-18: "So that resolution lives here once, exactly as the selection both event listings report over lives in [`super::EventSelection`] ... the two cannot drift apart over which event a replayed token names".

COPY 1 — the ledger-placement decision, src/ops/associate_accounts.rs:262-296:
  "match guard.classify_token(client_token, Self::NAME, &request_fingerprint) {\n            crate::state::TokenOutcome::Fresh => {"
  "                // Judged only once the ledger above has said this request has\n                // not been served yet, which is where every other tokened write\n                // of this service judges a gate that only governs PERFORMING\n                // the call"
  "                if let Some(account_id) =\n                    guard.account_a_configuration_applies_to(&hierarchy, &requested)\n                {"

COPY 2 — the same decision, src/ops/disassociate_accounts.rs:263-300:
  "match guard.classify_token(client_token, Self::NAME, &request_fingerprint) {\n            crate::state::TokenOutcome::Fresh => {"
  "                // Judged only once the ledger above has said this request has\n                // not been served yet, which is where every other tokened write\n                // of this service judges a gate that only governs PERFORMING\n                // the call"
  "                if let Some(account_id) =\n                    guard.account_a_configuration_applies_to(&hierarchy, &requested)\n                {"

COPY 1 — the store-derived answer, src/ops/associate_accounts.rs:371-374:
  "        let account_ids: Vec<String> = requested\n            .into_iter()\n            .filter(|account_id| guard.is_associated(account_id))\n            .collect();"

COPY 2 — the store-derived answer, src/ops/disassociate_accounts.rs:340-343:
  "        let account_ids: Vec<String> = requested\n            .into_iter()\n            .filter(|account_id| !guard.is_associated(account_id))\n            .collect();"

The shape the fix should take, already in this crate for a shared decision each handler words itself — src/state.rs:4600-4606 (`PageEntryRefusal`):
  "/// Why a `nextToken` a caller presented cannot enter a page walk: the two\n/// things a paginated operation refuses it for, each of which it words itself."

Test coverage that must stay unchanged: tests/all/account_association.rs, tests/all/account_disassociation.rs, tests/all/configured_account_membership_refusal.rs, tests/all/served_membership_replays_after_a_configuration.rs, tests/all/served_removal_replays_however_a_configuration_arrives.rs, tests/all/organization_member_pairing.rs, tests/all/empty_value_lists.rs (the `associate-names-no-account` / `disassociate-names-no-account` rows at lines 113-124) and tests/all/gated_operation_census.rs.

## Steps to Reproduce

1. Open src/ops/associate_accounts.rs and src/ops/disassociate_accounts.rs side by side from the `match guard.classify_token(..)` line to the end of `handle`.
2. Observe that the `TokenOutcome::Fresh` arm's configured-account refusal, its justification comment, the `ParameterMismatch`/`TokenInUse` arms and the closing store-derived answer are the same code and the same prose in both files, differing only in the error enum named and in the single `!` at disassociate_accounts.rs:342.
3. Read src/state.rs:47-57 and src/state/replayed_event.rs:14-18: for every OTHER pair of sibling operations in this crate the shared decision was moved into one `state::` module precisely so the copies cannot drift.
4. Confirm the drift is not hypothetical: the one rule still duplicated here (the refusal's placement relative to the client-token ledger) had to be fixed once per copy, by issues 20261208T045527Z-compute-optimizer-automation-disassociateaccounts-wrong-behavior.md and 20261208T164554Z-compute-optimizer-automation-associateaccounts-wrong-behavior--r4.md.
5. Move the sequence into one `state::` home that answers either the reported account ids or a refusal discriminant (the `PageEntryRefusal` shape), have each handler map that discriminant into its own modelled error, and re-run the suites named in the evidence: every response body and every assertion stays unchanged.
