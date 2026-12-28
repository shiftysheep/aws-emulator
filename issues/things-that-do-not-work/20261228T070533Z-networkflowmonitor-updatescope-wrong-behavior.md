Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 01595af37dee8ad5c2b76a2081d09fc99ec3ede8

# The update-replay window's census says every @idempotent update of this service carries a clientToken, while UpdateScope carries none and recognises no replay at all

_Filed: 2026-12-28T07:05:33Z_
_Operation: UpdateScope | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `01595af37dee8ad5c2b76a2081d09fc99ec3ede8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/update_tokens.rs` is this crate's single statement of what an `@idempotent` UPDATE of this service does with a replayed request, and it states that rule as a CENSUS over every such operation: its headline calls itself "The `clientToken` window every UPDATE of this service recognises a replay through", and the sentence under it opens "Each `@idempotent` update of this service carries an `@idempotencyToken` (`clientToken`) ... so one rule serves all of them". `src/state/create_tokens.rs` repeats the same claim from the other side: "It is the rule [`super::update_tokens`] already follows for every update of this service".

The model binds THREE `@idempotent` `Update*` operations, and the census is false for one of them. `UpdateScope` is `@idempotent` and its input declares NO `clientToken` member at all (`smithy_query(query="operation",operation="UpdateScope")`: `"idempotent": true`, input members `scopeId`, `resourcesToAdd`, `resourcesToDelete`). Correspondingly, `crate::state::Scope` carries no `update_tokens` field — only `Monitor` and `PerformanceMonitor` do — and `update_scope.rs` calls neither `update_replay` nor `remember_update`. The "one rule" serves two of the three, not "all of them".

The exclusion is not incidental: `UpdateScope` is precisely the update where replaying the identical request does NOT behave the way the census promises. Its handler gates on `state::entries_already_present` and refuses an addition the scope already holds with a 400, so a verbatim retry of an accepted `UpdateScope` is REFUSED rather than "answered with the record as it stands". That refusal is deliberate and pinned (`tests/all/control_plane_updates.rs:304-316`), so the defect is the census, not the handler: the two sentences have to name the two updates that actually carry a token (`UpdateMonitor`, `UpdatePerformanceMonitor`) and say that `UpdateScope` carries none, instead of claiming a rule that covers it.

A reader or fixer following the sentence as written looks for `Scope::update_replay` and for a `clientToken` on `UpdateScope` — neither exists and neither can, because the model gives the operation no such member — and is told nothing about the one update whose replay semantics differ.

The same module's window constant compounds it: `MAX_UPDATE_TOKENS`' doc (`src/state.rs:232-234`) points the reader at `[`Monitor::update_replayed`]`, a method this crate does not define (the method is `Monitor::update_replay`, `src/state.rs:447`), so the one cross-reference out of the census lands nowhere either.

## Evidence

The census, `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state/update_tokens.rs:3-13`:

    //! The `clientToken` window every UPDATE of this service recognises a replay
    //! through.
    //!
    //! Each `@idempotent` update of this service carries an `@idempotencyToken`
    //! (`clientToken`) and edits a record's lists, so one rule serves all of them: a
    //! token a record has already applied THIS change under is a replay, answered with
    //! the record as it stands, and a token that applied a DIFFERENT change is refused
    //! ("Don't reuse the same client token for other API requests"). The window lives
    //! here, next to the two functions that read and write it, so a record type added
    //! later recognises a replay the same way rather than spelling the rule a second
    //! time.

The same claim restated, `src/state/create_tokens.rs:19-21`:

    //! a refusal claiming the parameters differ. It is the rule
    //! [`super::update_tokens`] already follows for every update of this service,
    //! stated once here for the creates.

The model side that makes it false — `smithy_query(query="operation",operation="UpdateScope")`:

    "UpdateScope": {"input": {"scopeId": {...}, "resourcesToAdd": {...}, "resourcesToDelete": {...}},
     ... "http": {"uri": "/scopes/{scopeId}", "method": "PATCH", ...}, "idempotent": true}

— `@idempotent`, and no `clientToken` member anywhere in the input (compare `UpdatePerformanceMonitor`, whose input does declare `"clientToken": {"target": "UuidString", "idempotencyToken": true, ...}`). `OPERATIONS.md:215-221` renders the same: "## UpdateScope — **Traits:** @idempotent — **Input:** `scopeId` ..., `resourcesToAdd` ..., `resourcesToDelete` ...".

The crate side: the two record types that DO use the window —
`src/state.rs:424-429` (`Monitor`): `pub update_tokens: VecDeque<(String, String)>,`
`src/state/performance_monitors.rs:108-114` (`PerformanceMonitor`): `pub update_tokens: VecDeque<(String, String)>,`
— and `Scope` (`src/state.rs:353-381`), whose fields are `scope_id`, `scope_arn`, `region`, `status`, `targets`, `tags`, `succeeded_at`, `created_at` and nothing else. `grep -n 'update_replay\|remember_update' src/ops/` matches only `src/ops/update_monitor.rs:249,280` and `src/ops/update_performance_monitor.rs:232,264`; `src/ops/update_scope.rs` matches neither.

What `UpdateScope` does instead with a replayed request, `src/ops/update_scope.rs:251-260`:

            // An addition the scope ALREADY holds asks for something already true, so
            // the request is a fault rather than a no-op: it is refused with every
            // already-present pair named, and nothing is written.
            let already_present = crate::state::entries_already_present(&scope.targets, &to_add);
            if !already_present.is_empty() {
                return Err(UpdateScopeErrorModeled::ValidationException(
                    targets_already_in_scope(&already_present),
                )
                .into());
            }

Test coverage that pins that refusal (so the handler is correct and the census is the defect) — `tests/all/control_plane_updates.rs:304-316`:

            // Replaying the edit: a deletion the scope no longer holds is a no-op, so
            // an update that only deletes (or asks for nothing) lands on the same
            // targets again — while re-adding a target the first call put IN scope is
            // refused, because the scope already holds it. ...
            let replay = emulator.update_scope(&scope_id, row.body.clone()).await;
            ...
            if adds_again {
                assert_refused(&format!("{}: the replayed add", row.case), &replay);

(with the wording pinned at `tests/all/scope_region_of_record.rs:45` and `tests/all/scope_quota.rs:45`: `"invalid input -> (cannot add account/region pairs=[[{}]] as they are already in scope.)"`).

The dangling cross-reference out of the same rule, `src/state.rs:232-234`:

    /// How many `clientToken`s of already-applied updates a monitor remembers, so a
    /// replayed `@idempotent` update is recognized as a replay instead of applying
    /// twice ([`Monitor::update_replayed`]).

— while the method defined at `src/state.rs:447` is `pub fn update_replay(&self, token: Option<&str>, fingerprint: &str) -> UpdateReplay`; `grep -rn 'update_replayed' services/service-com-amazonaws-networkflowmonitor-networkflowmonitor` returns that doc line and nothing else.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state/update_tokens.rs:3-7`: the window is claimed for "every UPDATE of this service", because "Each `@idempotent` update of this service carries an `@idempotencyToken` (`clientToken`) ... so one rule serves all of them".
2. List that set from the model: `smithy_query(query="digest")` binds three `@idempotent` `Update*` operations — `UpdateMonitor`, `UpdatePerformanceMonitor`, `UpdateScope`.
3. Read `smithy_query(query="operation",operation="UpdateScope")`: `"idempotent": true`, and the input declares only `scopeId`, `resourcesToAdd` and `resourcesToDelete` — no `clientToken` member exists for a replay to be recognised through.
4. Grep the crate for the two functions the window is read and written through: `update_replay` / `remember_update` are called only from `src/ops/update_monitor.rs:249,280` and `src/ops/update_performance_monitor.rs:232,264`. `src/ops/update_scope.rs` calls neither, and `crate::state::Scope` (`src/state.rs:353-381`) has no `update_tokens` field at all, unlike `Monitor` (`src/state.rs:429`) and `PerformanceMonitor` (`src/state/performance_monitors.rs:114`).
5. Confirm the exclusion changes behaviour rather than being cosmetic: send one `PATCH /scopes/{scopeId}` with `resourcesToAdd` naming a new account/Region pair (200), then send the byte-identical request again — `src/ops/update_scope.rs:251-260` answers 400 `ValidationException` "invalid input -> (cannot add account/region pairs=[[...]] as they are already in scope.)", the opposite of the "answered with the record as it stands" the census promises for every `@idempotent` update. `tests/all/control_plane_updates.rs:304-316` asserts exactly that refusal, with its reason stated, so the handler is the pinned side.
6. Read `src/state/create_tokens.rs:19-21`, which repeats the same false claim ("the rule [`super::update_tokens`] already follows for every update of this service"), and `src/state.rs:234`, whose `[`Monitor::update_replayed`]` link names a method the crate does not define (`grep -rn update_replayed` matches only that doc line; the method is `update_replay`, `src/state.rs:447`).
