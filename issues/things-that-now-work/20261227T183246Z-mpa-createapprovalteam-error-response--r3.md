Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 8bc01e0b7f9419d9d97478307aa606bab237496f

# The M-of-N refusal (and the PendingWindowDays one) interpolate a request value without the message bound state.rs says EVERY such refusal goes through

_Filed: 2026-12-27T18:32:46Z_
_Operation: CreateApprovalTeam | Class: error-response_

> _Note: this issue was identified against the code base at commit `8bc01e0b7f9419d9d97478307aa606bab237496f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states one rule for the text of a refusal three times over: a message built by interpolating a value the request carried is held to `Message`'s modelled `@length(max: 1000)` by the one helper `bounded_message`. The module header says it of every such message, `bounded_message`'s own doc says every refusal built from a request value "goes through here", and `repeated_identity`'s doc says its message is held to that bound "like every refusal that quotes a request value back".

Two refusal constructors in that same module break the rule they are documented under:

* `unsatisfiable_m_of_n` (state.rs:4465) builds its `ValidationException` with a bare `format!` that quotes `ApprovalStrategy.MofN.MinApprovalsRequired` — a value straight off the request — and never calls `bounded_message`. It sits 70 lines below `repeated_identity`, which does call it, and the doc of the two paths that raise them says they lift the second "exactly as both paths already lift [`repeated_identity`]". `CreateApprovalTeam` (and `UpdateApprovalTeam`) lift the exception onto their error channel unchanged, so no handler re-applies the bound either.
* `DeletionScheduleRefusal::message` (state.rs:1202) does the same for `PendingWindowDays`, and `StartActiveApprovalTeamDeletion`'s `schedule_refusal_error` puts that string into `ValidationException { message }` verbatim.

No comment, test or doc in the crate records these two as exceptions — the suite that pins the rule is even named `every_refusal_that_quotes_a_request_value_keeps_its_modelled_message_bound`, and its table drives five other refusals and neither of these. Nothing observable follows today, because both quoted members are `i32`s whose widest rendering leaves the sentence near 100 characters: the defect is that the crate asserts an invariant in three places that two of its own refusal constructors do not hold, so the next refusal that quotes a longer request member gets copied from the unbounded pair.

## Evidence

The rule, stated three times.

`services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:282-285`:
```
//! Whatever the sentence, a refusal is a modelled response shape: every `Message` this
//! service declares is `@length(max: 1000)` while the members a refusal quotes back run
//! to 2048 characters on their own, so every message built by interpolating a request
//! value is held to that bound by [`bounded_message`].
```
`state.rs:4854-4857` (`bounded_message`'s own doc):
```
/// Every `Message` member of every error this service declares is `@length(max: 1000)`,
/// so this is the one bound, and every refusal built by interpolating a value the
/// REQUEST carried goes through here: a refusal is a modelled response shape, and a
/// request within its own constraints can never make this service answer outside them.
```
`state.rs:4378-4383` (the sibling refusal of the same two write paths):
```
/// Neither member is `@sensitive`, so the refusal names the pair that was repeated —
/// held, like every refusal that quotes a request value back, to the bound its own
/// `Message` member declares ([`bounded_message`])
```
and its body honours it, `state.rs:4392-4397`:
```
            return Some(ValidationException {
                message: bounded_message(format!(
                    "Approvers names the same identity more than once ({identity_id} from \
                     {source_arn}); each approver must be a distinct identity."
                )),
```

The other side — the two constructors that skip the helper.
`state.rs:4471-4476`:
```
    (min_approvals_required > approver_count).then(|| ValidationException {
        message: format!(
            "ApprovalStrategy.MofN.MinApprovalsRequired ({min_approvals_required}) must not \
             exceed the number of Approvers ({approver_count})."
        ),
    })
```
`state.rs:1204-1206`:
```
            Self::WindowDays(days) => format!(
                "PendingWindowDays ({days}) must be between 1 and {MAX_PENDING_WINDOW_DAYS} days."
            ),
```
and the handlers lift both unchanged — `src/ops/create_approval_team.rs:330-336`:
```
        if let Some(unsatisfiable) =
            crate::state::unsatisfiable_m_of_n(approval_strategy, input.approvers.len())
        {
            return Err(
                CreateApprovalTeamErrorModeled::ValidationException(unsatisfiable).into()
            );
```
`src/ops/start_active_approval_team_deletion.rs:193-198`:
```
    let message = refusal.message();
    match refusal {
        crate::state::DeletionScheduleRefusal::WindowDays(_) => {
            StartActiveApprovalTeamDeletionErrorModeled::ValidationException(
                ValidationException { message },
            )
```

Test coverage: `tests/all/refusal_message_bound.rs:13-15` restates the rule ("every message built by interpolating a value the request carried is held to the member's bound") and its test `every_refusal_that_quotes_a_request_value_keeps_its_modelled_message_bound` (line 448) drives the unattachable-policy, repeated-identity (create and update), session-status-filter and identity-source-in-use refusals (`cases()`, lines 330-441) — neither the M-of-N nor the `PendingWindowDays` refusal is a row. `tests/all/write_path_input_validation.rs` pins the M-of-N wording itself, so routing it through `bounded_message` changes no assertion (the sentence is far inside the bound).

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:282-285` and `:4854-4857`: every message built by interpolating a value the request carried is stated to go through `bounded_message`.
2. Read `state.rs:4378-4383` and `:4392-4397`: `repeated_identity`, raised by the same two write paths, says the rule holds for "every refusal that quotes a request value back" and calls the helper.
3. Read `state.rs:4471-4476`: `unsatisfiable_m_of_n` interpolates the request's `MinApprovalsRequired` with a bare `format!` and never calls `bounded_message`.
4. Read `src/ops/create_approval_team.rs:330-336` and `src/ops/update_approval_team.rs:321-329`/`:420-427`: both lift that exception onto their error channel unchanged, so no handler applies the bound either.
5. Read `state.rs:1204-1206` and `src/ops/start_active_approval_team_deletion.rs:193-198`: the `PendingWindowDays` refusal is the second message built from a request value without the helper.
6. Read `tests/all/refusal_message_bound.rs:330-441`: the suite that pins the rule has no row for either refusal, and no comment in the crate records them as exceptions.
