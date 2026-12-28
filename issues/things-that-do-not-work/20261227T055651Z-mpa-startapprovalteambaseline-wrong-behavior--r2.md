Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4731454d787dc429463aca1f847e6a7dd27bd74a

# StartApprovalTeamBaseline's header enumerates three ValidationException refusals while the handler decides five — including the session ceiling state.rs names this very operation as reporting that way

_Filed: 2026-12-27T05:56:51Z_
_Operation: StartApprovalTeamBaseline | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4731454d787dc429463aca1f847e6a7dd27bd74a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`start_approval_team_baseline.rs`'s header closes its refusal list with a complete-sounding enumeration of the causes this operation answers `ValidationException` (400) for: "a team that is not `ACTIVE`, an `ApproverIds` entry that is not an approver of that team, and an approver who is already asked by an outstanding baseline session of that team … earn the modelled `ValidationException` (400), this operation declaring no `ConflictException`."

The handler decides FIVE such refusals, not three. Two are missing from the census:

1. `ApproverIds` naming the same approver twice (`handle`, before the store is even reached) — a request-only rule the handler's own inline comment describes as a rule of its own, "settled by the list alone, so it is decided here, beside the ARN grammar above and before this store is reached".
2. The store's session ceiling (`state.session_ceiling_refusal()`), lifted into the `ValidationException` this operation declares.

The second is not merely unmentioned: `state.rs` documents it against THIS operation by name — `MAX_SESSIONS`'s doc says "`StartApprovalTeamBaseline` declares no quota error, so it reports the ceiling with the `ValidationException` (400) it does declare" — so the crate states a refusal of this operation in one place that the operation's own header census denies. The two sibling session-starting handlers both carry that refusal in their headers (`start_active_approval_team_deletion.rs` has a bullet for it, `update_approval_team.rs` has one for its 402 form), so this header is the only one of the three that omits it.

Nothing behavioural follows — both refusals are decided and both are exercised by the suites. The defect is the census: it is what a maintainer diffs against the handler body before adding or removing a rule on this path, and a reader who trusts it concludes that a repeated `ApproverIds` entry and a request past the session ceiling are served. Listing the two missing refusals leaves every response and every existing test unchanged.

## Evidence

The census — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/start_approval_team_baseline.rs:22-27`:
```
//! needs rather than what this operation reports; a team that is not
//! `ACTIVE`, an `ApproverIds` entry that is not an approver of that team, and an approver
//! who is already asked by an outstanding baseline session of that team
//! ([`crate::state::ComAmazonawsMpaAwsfluffycoreserviceState::approver_with_pending_baseline_session`])
//! earn the modelled `ValidationException` (400), this operation declaring no
//! `ConflictException`.
```

The first refusal it omits — `src/ops/start_approval_team_baseline.rs:204-216`:
```
        let mut seen = ::std::collections::BTreeSet::new();
        for approver_id in &requested {
            if !seen.insert(approver_id.as_str()) {
                return Err(StartApprovalTeamBaselineErrorModeled::ValidationException(
                    ValidationException {
                        message: crate::state::bounded_message(format!(
                            "ApproverIds names approver '{approver_id}' more than once; each \
                             approver may take part in a session once."
```

The second — `src/ops/start_approval_team_baseline.rs:322-331`:
```
        // The store is bounded, so a caller looping on this operation cannot grow this
        // process's memory without end. The predicate and its sentence live once, beside
        // the bound itself in `crate::state`; this operation declares no quota error, so
        // the ceiling is reported with the `ValidationException` (400) it does declare.
        if let Some(message) = state.session_ceiling_refusal() {
            return Err(StartApprovalTeamBaselineErrorModeled::ValidationException(
                ValidationException { message },
            )
            .into());
        }
```
which `src/state.rs:437-444` states against this operation by name:
```
/// Largest number of sessions the store will hold.
///
/// A ceiling, not a fidelity claim, and the same bound (and the same reason) as
/// [`MAX_APPROVAL_TEAMS`]: nothing authenticates a caller of this emulator, so without
/// one a client looping on `StartApprovalTeamBaseline` grows this process's heap and the
/// per-request [`ComAmazonawsMpaAwsfluffycoreserviceState::materialize_due`] walk without
/// bound. `StartApprovalTeamBaseline` declares no quota error, so it reports the ceiling
/// with the `ValidationException` (400) it does declare.
```

The sibling headers that DO carry that refusal — `src/ops/start_active_approval_team_deletion.rs:44-47`:
```
//! * A caller looping on this operation cannot grow this process's memory without end:
//!   the store's session ceiling ([`crate::state::MAX_SESSIONS`]) is reported with the
//!   `ValidationException` (400) this operation declares, since it declares no quota
//!   error.
```
and `src/ops/update_approval_team.rs:57-58`:
```
//! * A request that would take the store past its session ceiling earns the modelled
//!   `ServiceQuotaExceededException` (402).
```

Test coverage the fix must leave untouched: `tests/all/session_store_ceiling.rs:100-107` drives the ceiling over all three starters (`Self::Baseline, Self::ActiveDeletion, Self::Update`), and `tests/all/pending_baseline_session_uniqueness.rs` / `tests/all/baseline_session_minting.rs` pin the other refusals of this handler. A documentation-only correction changes no assertion.

## Steps to Reproduce

1. Read `src/ops/start_approval_team_baseline.rs:22-27`: the header enumerates three causes that "earn the modelled `ValidationException` (400)".
2. Read the handler body: `src/ops/start_approval_team_baseline.rs:204-216` returns a fourth `ValidationException` for an `ApproverIds` list naming one approver twice, and `:326-331` returns a fifth for the store's session ceiling.
3. Read `src/state.rs:437-444`: `MAX_SESSIONS`'s doc states that `StartApprovalTeamBaseline` reports the ceiling with its `ValidationException` — a refusal the operation's own header census does not list.
4. Read `src/ops/start_active_approval_team_deletion.rs:44-47` and `src/ops/update_approval_team.rs:57-58`: both sibling session-starting handlers list the ceiling refusal in their own headers, so this one is the only omission.
