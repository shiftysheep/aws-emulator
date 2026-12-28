Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 7cdaa8adbf4c25d5f9dce15cb168b817ac6ee6b5

# MAX_SESSIONS' doc — the one place the session ceiling's reason is stated — names one of the three session-starting operations and states a refusal mapping two of them break

_Filed: 2026-12-27T12:11:28Z_
_Operation: UpdateApprovalTeam | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7cdaa8adbf4c25d5f9dce15cb168b817ac6ee6b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::session_ceiling_refusal` is the single gate every operation that records a session consults, and its own doc delegates the justification of the bound to `MAX_SESSIONS`: "[`MAX_SESSIONS`]'s own doc owns the reason for the bound". That doc then states the rule for `StartApprovalTeamBaseline` alone — both the looping risk ("a client looping on `StartApprovalTeamBaseline`") and the error the ceiling is reported with ("`StartApprovalTeamBaseline` declares no quota error, so it reports the ceiling with the `ValidationException` (400) it does declare").

Three handlers of this crate call `session_ceiling_refusal`, and the sentence that closes `MAX_SESSIONS`' doc is false for one of them: `UpdateApprovalTeam` lifts the ceiling into the `ServiceQuotaExceededException` (402) its model declares, not into a `ValidationException` (400). `StartActiveApprovalTeamDeletion` is the third caller and is named by neither clause, although it is just as able to grow the store by looping.

Nothing behavioural follows — all three handlers refuse correctly, each with the error its own model declares, and the crate's own suite pins exactly that split. The defect is that the constant whose doc the shared gate points at as the owner of the rule describes one third of it, so a maintainer adding a fourth session-starting operation (or changing the bound) reads a census that names one caller and one error class where the crate has three callers and two error classes. Stating the reason over all three callers (or dropping the per-operation error clause, which `session_ceiling_refusal` already says is "per operation, the way the model fixes it") leaves every response and every test unchanged.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:437-445`:
```
/// Largest number of sessions the store will hold.
///
/// A ceiling, not a fidelity claim, and the same bound (and the same reason) as
/// [`MAX_APPROVAL_TEAMS`]: nothing authenticates a caller of this emulator, so without
/// one a client looping on `StartApprovalTeamBaseline` grows this process's heap and the
/// per-request [`ComAmazonawsMpaAwsfluffycoreserviceState::materialize_due`] walk without
/// bound. `StartApprovalTeamBaseline` declares no quota error, so it reports the ceiling
/// with the `ValidationException` (400) it does declare.
pub const MAX_SESSIONS: usize = 1_000;
```

The gate that points at it, `src/state.rs:4327-4332`:
```
    /// The ONE place the store's session ceiling is decided and worded, so the operations
    /// that start a session cannot drift apart in the count they compare, the comparison
    /// they make or the words they refuse with — [`MAX_SESSIONS`]'s own doc owns the reason
    /// for the bound. Only the ERROR stays per operation, the way the model fixes it: each
    /// caller lifts this sentence into the error IT declares for a request it cannot
    /// satisfy, exactly as every create lifts [`tags_past_resource_ceiling`] into its own.
```

The other side — the caller the final sentence contradicts, `src/ops/update_approval_team.rs:478-485`:
```
            if let Some(message) = state.session_ceiling_refusal() {
                return Err(
                    UpdateApprovalTeamErrorModeled::ServiceQuotaExceededException(
                        ServiceQuotaExceededException { message },
                    )
                    .into(),
                );
            }
```
and the third caller the census names nowhere, `src/ops/start_active_approval_team_deletion.rs:293-300`:
```
                if let Some(message) = state.session_ceiling_refusal() {
                    return Err(
                        StartActiveApprovalTeamDeletionErrorModeled::ValidationException(
                            ValidationException { message },
                        )
                        .into(),
                    );
```

The crate's own suite states the complete rule the constant's doc does not — `tests/all/session_store_ceiling.rs:3-8` ("End-to-end tests pinning the store's session ceiling on EVERY operation that starts a session… The rule all three hold") and `tests/all/session_store_ceiling.rs:122-126`:
```
    fn refusal(self) -> (u16, &'static str) {
        match self {
            Self::Baseline | Self::ActiveDeletion => (400, "ValidationException"),
            Self::Update => (402, "ServiceQuotaExceededException"),
```

Test coverage a documentation-only fix must leave untouched: `tests/all/session_store_ceiling.rs` (all three operations and both error classes) and `tests/all/refused_write_mints_nothing.rs`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4327-4332`: `session_ceiling_refusal` is "the ONE place the store's session ceiling is decided and worded" and defers the reason to "[`MAX_SESSIONS`]'s own doc".
2. Read `src/state.rs:437-445`: that doc names `StartApprovalTeamBaseline` as the looping risk and closes with "`StartApprovalTeamBaseline` declares no quota error, so it reports the ceiling with the `ValidationException` (400) it does declare".
3. Run `grep -rn 'session_ceiling_refusal' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/`: three handlers call it — `start_approval_team_baseline.rs:326`, `start_active_approval_team_deletion.rs:293` and `update_approval_team.rs:478`.
4. Read `src/ops/update_approval_team.rs:478-485`: it lifts the ceiling into `ServiceQuotaExceededException` (402), not the `ValidationException` (400) the census states.
5. Read `tests/all/session_store_ceiling.rs:3-8` and `:122-126`: the suite pins the ceiling on all three operations and maps `Update` to `(402, "ServiceQuotaExceededException")`, so the census in `MAX_SESSIONS` describes one of the three callers and one of the two error classes.
