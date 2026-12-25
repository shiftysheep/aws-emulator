Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 6f8fc9309ccd3e3714c91de8cee20645006dcd75

# The due instant of an accepted change is computed in DeleteWorkspace as well as in the one place state.rs says computes it

_Filed: 2026-12-25T05:01:59Z_
_Operation: DeleteWorkspace | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6f8fc9309ccd3e3714c91de8cee20645006dcd75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PendingTransition` is the record of "a change the clock owes a workspace: the instant it falls due, and what it does to the workspace from then on", and its only constructor, `PendingTransition::returning_to_active`, states in its own documentation that it is THE one place that computes the span an accepted call's change falls due after (`now + LIFECYCLE_TRANSITION`).

`DeleteWorkspace` is a call this service accepts (202, `SUCCESS_STATUS: u16 = 202u16`) and it does not go through any constructor: it builds a `PendingTransition` struct literal and computes `now + crate::state::LIFECYCLE_TRANSITION` itself. So the sentence "this is the one place that computes it" is false of the crate as written, and the two copies can drift: a change to how the due instant of an accepted change is derived (a floor, a jitter, a clamp, a per-status span) applied at the constructor would silently leave the deletion's removal falling due by the old derivation, and the only signal would be a lifecycle test for one operation passing while another fails.

The defect is the duplicated computation, not any answer: the delete's owed change is `OwedChange::Removal` rather than a return to `ACTIVE`, which is exactly why it cannot reuse `returning_to_active` — the missing piece is a sibling constructor for the removal transition, so the span is derived in one place for both owed changes. Every response byte and every existing test stays the same.

## Evidence

The claim, in the crate's own words — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs:413-427`:

```
413 impl PendingTransition {
414     /// The return to `ACTIVE` the clock owes a workspace an asynchronous change
415     /// was accepted for, falling due one [`LIFECYCLE_TRANSITION`] after the call
416     /// at `now`.
417     ///
418     /// Every call this service ACCEPTS leaves the same transition behind — the
419     /// span and the status owed out of the progressive one do not depend on which
420     /// call started the work — so this is the one place that computes it. See
421     /// [`Workspace::accept_change`], which is how a call on a STORED workspace
422     /// accepts one.
423     pub fn returning_to_active(now: SystemTime) -> Self {
424         Self {
425             due: now + LIFECYCLE_TRANSITION,
426             owed: OwedChange::Status(WORKSPACE_ACTIVE.to_string()),
427         }
```

The second copy — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/delete_workspace.rs:201-208`:

```
201             // Accepted, not finished: the workspace reports `DELETING` and the clock
202             // owes the store its removal, after which the id names nothing.
203             workspace.status = crate::state::WORKSPACE_DELETING.to_string();
204             workspace.pending = Some(crate::state::PendingTransition {
205                 due: now + crate::state::LIFECYCLE_TRANSITION,
206                 owed: crate::state::OwedChange::Removal,
207             });
208             workspace.modified = now;
```

`grep -n "LIFECYCLE_TRANSITION|PendingTransition" src/` finds the span computed at exactly these two sites and nowhere else (`state.rs:425`, `delete_workspace.rs:205`), while `create_workspace.rs:397` and `state.rs:758` (`Workspace::accept_change`) both go through the constructor.

Test coverage that must stay green and unchanged:
* `tests/all/accepted_change_transition.rs:455-459` pins the span for the constructor side (`left.due >= before + LIFECYCLE_TRANSITION && left.due <= after + LIFECYCLE_TRANSITION`);
* the delete side's `OwedChange::Removal` and its span are driven by `tests/all/workspace_lifecycle.rs:191,1086,1096`, `tests/all/delete_reports_stored_record_ids.rs:20,37`, `tests/all/state_roundtrip/workspace_in_flight_status.rs:39`, `tests/all/state_roundtrip/license_lifecycle.rs:559` (`Some(OwedChange::Removal) => await_removed(...)`) and `tests/all/workspace_grafana_api.rs:1135`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs:413-428` and note the documented claim that `PendingTransition::returning_to_active` is "the one place that computes" the span an accepted change falls due after.
2. Read `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/delete_workspace.rs:201-208` and note the second computation of `now + crate::state::LIFECYCLE_TRANSITION` in a `PendingTransition` struct literal.
3. Run `grep -n 'LIFECYCLE_TRANSITION\|PendingTransition' services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src -r`: the span is derived at `state.rs:425` and `delete_workspace.rs:205`, while every other accepting call (`create_workspace.rs:397`, `state.rs:758`) reaches it through the constructor.
4. Observe the drift: changing the derivation at `state.rs:425` alone leaves `DeleteWorkspace`'s removal falling due by the old rule, with `tests/all/accepted_change_transition.rs` still passing.
