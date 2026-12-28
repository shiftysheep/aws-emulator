Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4731454d787dc429463aca1f847e6a7dd27bd74a

# Session::for_team's doc names two of the three operations that mint a session through it, while SessionKind, the sessions field, start_session and the suite that pins the path all name three

_Filed: 2026-12-27T05:56:51Z_
_Operation: StartActiveApprovalTeamDeletion | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4731454d787dc429463aca1f847e6a7dd27bd74a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Session::for_team` is the single constructor every stored `Session` of this service is built in. Its own doc states the rule that makes that single constructor worth having — "so the baseline session `StartApprovalTeamBaseline` starts and the update session `UpdateApprovalTeam` puts a requested change in cannot drift apart in any member but the two that differ" — and names only TWO of the three operations that reach it. The deletion session `StartActiveApprovalTeamDeletion` starts goes through the very same call (`state.start_session(crate::state::SessionKind::Deletion, …)`), so it is a third caller the sentence silently leaves out of the invariant it states.

Every other statement of the same rule in this crate names three: `SessionKind`'s own doc ("Three operations of this model put a request to a team's approvers"), the `sessions` field's doc ("Each of the three operations that put a request to a team's approvers records one here through [`Self::start_session`] … ([`SessionKind`] enumerates the three)"), `start_session`'s doc ("the one path every operation of this service that starts a session goes through"), and `tests/all/session_minting_path.rs`, the suite that pins exactly this invariant and names `Session::for_team` as the function under test ("Three operations start a session, and the table drives all three").

Nothing behavioural follows — the deletion session really is built by this one constructor, which is why the suite passes. The defect is that the rule is restated in five places and this copy has drifted: a maintainer who reads `for_team`'s doc before changing a member of the record reads an invariant covering two of the three session kinds and may reason that the deletion session is built elsewhere. This is the same drift a prior fix already removed from three sibling handler headers (`20261226T070350Z-mpa-cancelsession-wrong-behavior`, which named `StartApprovalTeamBaseline` as the recorder of every stored session); the copy inside `state.rs` survived it. Naming the third operation (or deferring to `SessionKind`, as the `sessions` field's doc does) changes no response and no assertion.

## Evidence

The two-of-three side — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2432-2437`:
```
    /// The ONE place a session record is built, so the baseline session
    /// `StartApprovalTeamBaseline` starts and the update session `UpdateApprovalTeam`
    /// puts a requested change in cannot drift apart in any member but the two that
    /// differ: the [`SessionKind`] and the approvers the session asks — and each of those
    /// approvers is projected off the team's own record in one place too
    /// ([`SessionApprover::asking`]).
```

The three-of-three side, in the same file. `src/state.rs:2312-2320`:
```
/// What a session was started FOR, which is what fixes the action it reports.
///
/// Three operations of this model put a request to a team's approvers:
/// `StartApprovalTeamBaseline` starts a baseline session, `UpdateApprovalTeam` puts the
/// change it was asked for to the team that has to approve it, and
/// `StartActiveApprovalTeamDeletion` puts the deletion of an active team to it
```
with the enum itself, `src/state.rs:2325-2329`:
```
pub enum SessionKind {
    Baseline,
    Update,
    Deletion,
}
```
`src/state.rs:3349-3352`:
```
    /// Every approval session, keyed by its ARN. Each of the three operations that put a
    /// request to a team's approvers records one here through [`Self::start_session`] and
    /// `GetSession` reports it, so every one of them and that read see one and the same
    /// record ([`SessionKind`] enumerates the three).
```
`src/state.rs:4347-4348` (`start_session`, the only caller of `for_team`):
```
    /// Record a NEW session for `team` and answer its ARN — the one path every operation
    /// of this service that starts a session goes through.
```

The third caller the sentence omits — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/start_active_approval_team_deletion.rs:314-320`:
```
                let Some(session_arn) = state.start_session(
                    crate::state::SessionKind::Deletion,
                    &team_record,
                    session_approvers,
                    crate::state::request_region(ctx.parts()),
                    now,
                ) else {
```

Test coverage the fix must leave untouched — `services/service-com-amazonaws-mpa-awsfluffycoreservice/tests/all/session_minting_path.rs:6-17` pins this exact invariant over all three operations and names the function:
```
//! team's approvers records the session through the single store path
//! (`state::ComAmazonawsMpaAwsfluffycoreserviceState::start_session`, which builds the
//! record in `state::Session::for_team`), so sessions started by DIFFERENT operations
//! carry the same shape …
//! Three operations start a session, and the table drives all three:
//! `StartApprovalTeamBaseline`, `UpdateApprovalTeam` and
//! `StartActiveApprovalTeamDeletion` (the operations `state::SessionKind` enumerates).
```
`tests/all/sessions_of_every_kind.rs`, `tests/all/approval_sessions.rs` and `tests/all/active_team_deletion_approval.rs` pin the recorded shape of a deletion session; a documentation-only correction changes no assertion in any of them.

## Steps to Reproduce

1. Read `src/state.rs:2432-2437`: `Session::for_team`'s doc states the single-constructor invariant over "the baseline session `StartApprovalTeamBaseline` starts and the update session `UpdateApprovalTeam` puts a requested change in" — two operations.
2. Read `src/state.rs:2312-2329`: `SessionKind`'s doc says "Three operations of this model put a request to a team's approvers" and the enum carries `Baseline`, `Update`, `Deletion`.
3. Read `src/state.rs:3349-3352` and `src/state.rs:4347-4348`: the `sessions` field says "Each of the three operations … records one here through [`Self::start_session`]", and `start_session` is "the one path every operation of this service that starts a session goes through".
4. Read `src/ops/start_active_approval_team_deletion.rs:314-320`: the deletion handler calls that same `start_session` with `SessionKind::Deletion`, so it reaches `Session::for_team` like the other two.
5. Read `tests/all/session_minting_path.rs:6-17`: the suite that pins the rule names `state::Session::for_team` and drives all three operations, so the function's own doc is the one place in this crate that states the rule over two of them.
