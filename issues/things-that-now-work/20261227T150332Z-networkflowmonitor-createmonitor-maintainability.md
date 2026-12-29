Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 4c968defae1b088c31cad64b56580ae5c6f9370a

# The "a resource list past its ceiling is the modelled 400 naming the member" rule is implemented in the handlers and again in state.rs

_Filed: 2026-12-27T15:03:32Z_
_Operation: CreateMonitor | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4c968defae1b088c31cad64b56580ae5c6f9370a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds every list-shaped member of a record to a stored ceiling and refuses a request past it with `ValidationException(field_validation(<member>, <reason>(named)))`. That one rule — iterate the request's `(member, length)` pairs, find the first past the ceiling, render the refusal from the member name and the length — is written out independently in at least three places in this crate's own code: `state::request_overflow` (for `UpdateMonitor`'s four lists), the inline loop in `CreateMonitor`'s handler (for its two lists, with the SAME ceiling `MAX_MONITOR_RESOURCES` and the SAME reason renderer `too_many_resources`), and the inline loop in `UpdateScope`'s handler (same shape, with `MAX_SCOPE_TARGETS` / `too_many_targets`), plus the single-member variant in `CreateScope`.

The copies are load-bearing on each other: `CreateMonitor`'s own comment says its check exists so that "the cap cannot be sidestepped by creating the oversized monitor instead of growing it", and `UpdateScope`'s comment points at the other copy by name ("this is the belt the monitor lists wear too (`state::request_overflow`)"). Because the rule lives in three bodies rather than one, a change to how an over-long list is refused — which member is named, whether the raw or the deduped length is measured, the order the pairs are examined in — reaches only the copy that is edited, and the sidestep the comments warn about is exactly what a drift between a create's copy and an update's copy reopens.

A single helper in `state.rs` taking the `(member, length)` pairs, the ceiling and the reason renderer, called from `request_overflow`, `CreateMonitor`, `CreateScope` and `UpdateScope`, leaves every refusal byte for byte as it is (same class, same member, same sentence) and every existing test unchanged, while making the rule editable once.

## Evidence

Copy 1 — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1003-1037`:

    pub fn request_overflow(input: &UpdateMonitorInput) -> Option<(&'static str, String)> {
        [
            ("localResourcesToAdd", input.local_resources_to_add.as_deref().unwrap_or_default().len()),
            ...
        ]
        .into_iter()
        .find(|(_, named)| *named > MAX_MONITOR_RESOURCES)
        .map(|(member, named)| (member, too_many_resources(named)))
    }

its doc (state.rs:994-1002): "Which member of an `UpdateMonitor` request this service will not accept on the request's own terms, and why ... This is the FIRST thing the handler checks, before it reads the monitor, fingerprints the request or merges anything".

Copy 2 — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/create_monitor.rs:276-292`, the same ceiling and the same reason renderer written out again:

    // Neither resource list carries a `@length`, so the boundary validator caps
    // neither: a monitor this emulator cannot hold is refused here, with the
    // same ceiling `UpdateMonitor` enforces, so the cap cannot be sidestepped by
    // creating the oversized monitor instead of growing it.
    for (member, named) in [
        ("localResources", local_resources.len()),
        ("remoteResources", remote_resources.len()),
    ] {
        if named > crate::state::MAX_MONITOR_RESOURCES {
            return Err(CreateMonitorErrorModeled::ValidationException(
                crate::state::field_validation(
                    member,
                    crate::state::too_many_resources(named),
                ),
            )
            .into());
        }
    }

Copy 3 — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_scope.rs:184-200`, the same loop for the scope ceiling, whose comment names copy 1:

    // Before the store is reached at all: neither list this request carries
    // may name more targets than one scope holds. `TargetResourceList` carries
    // `@length(1, 1000)`, so the boundary validator lets far more than that
    // through — this is the belt the monitor lists wear too
    // (`state::request_overflow`), so one request can never allocate past the
    // ceiling the stored list is held to below.
    for (member, named) in [
        ("resourcesToAdd", to_add.len()),
        ("resourcesToDelete", to_delete.len()),
    ] {
        if named > crate::state::MAX_SCOPE_TARGETS {
            return Err(UpdateScopeErrorModeled::ValidationException(
                crate::state::field_validation(member, crate::state::too_many_targets(named)),
            )
            .into());
        }
    }

Copy 4 — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/create_scope.rs:241-249`, the single-member variant of the same rule.

Test coverage that must stay green and unchanged: `tests/all/monitor_local_resource_floor.rs` (the monitor list floor/ceiling refusals), `tests/all/scope_create_target_rules.rs` and `tests/all/scope_quota.rs` (the scope `targets` ceiling), `tests/all/control_plane_updates.rs` (UpdateScope's refusals), and `tests/all/error_message_rules.rs:1900-1924` (the exact wording of a member-bound refusal).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs` at line 1003 and read `request_overflow`: the rule is "find the first (member, length) pair past the ceiling and refuse with `field_validation(member, too_many_resources(named))`".
2. Open `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/create_monitor.rs` at line 279 and read the inline loop: the same ceiling (`MAX_MONITOR_RESOURCES`), the same reason renderer (`too_many_resources`) and the same refusal, written out a second time.
3. Open `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_scope.rs` at line 190 and read the third copy — whose own comment points at `state::request_overflow` as "the belt the monitor lists wear too" — and `create_scope.rs:241` for the single-member fourth.
4. Observe that editing the rule in any one copy (which member is named, whether the raw or the deduped length is measured, the order the pairs are examined) leaves the others as they were, which is the create-vs-update sidestep `create_monitor.rs:276-279` says the check exists to prevent.
