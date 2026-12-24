Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: bc9a4872060ed3a3e1738a8454505a004b1a6fa1

# The "transient status now, settled status later, owed discovery result carried forward" step is written out twice instead of in the one place the crate already has for it

_Filed: 2026-12-23T06:44:27Z_
_Operation: StartApplication | Class: maintainability_

> _Note: this issue was identified against the code base at commit `bc9a4872060ed3a3e1738a8454505a004b1a6fa1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Moving an application to a transient `ApplicationStatus` now and owing it the settled one a `TRANSITION_SPAN` later — while carrying forward the discovery result and status message a superseded change already owed — is one rule, and `StartApplication` and `StopApplication` each spell it out in full. The two copies differ only in the pair of `APPLICATION_STATUS_*` constants; the `application.status = <transient>` assignment, the `file_pending(now, PendingChange::Status { .. })` call, and both `owed_discovery_status()` / `owed_status_message()` carry-forward reads are identical.

The crate already demonstrates the fix for the sibling resource: `StoredDbms::transition(now, transient, settled)` exists precisely so `stop()` and `start()` do not each write the "transient now, settled later" pair out, and `StoredApplication::file_pending`'s own doc calls itself "the ONE place a control call of this service files work on an application". The status assignment and the two carry-forward reads sit outside that one place, so a change to how a superseded discovery result is carried forward has to be made in two handlers and can drift between a start and a stop.

Folding the pair into one `StoredApplication` method (the counterpart of `StoredDbms::transition`) that both handlers call leaves every response byte-identical and every existing test unchanged.

## Evidence

Copy 1, `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/start_application.rs:207-226`:
```
        application.status = crate::state::APPLICATION_STATUS_STARTING.to_string();
        application.file_pending(
            now,
            crate::state::PendingChange::Status {
                status: crate::state::APPLICATION_STATUS_ACTIVATED.to_string(),
...
                discovery_status: application.owed_discovery_status().to_string(),
...
                status_message: application.owed_status_message(),
            },
        );
```

Copy 2, `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:317-335`:
```
    application.status = crate::state::APPLICATION_STATUS_STOPPING.to_string();
    application.file_pending(
        now,
        crate::state::PendingChange::Status {
            status: crate::state::APPLICATION_STATUS_STOPPED.to_string(),
...
            discovery_status: application.owed_discovery_status().to_string(),
...
            status_message: application.owed_status_message(),
        },
    );
```

The one-place helper the crate already has for the same shape on the connected DBMS, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:807-815`:
```
    /// Put the DBMS in `transient` now and owe it `settled` one [`TRANSITION_SPAN`] from
    /// now, so a caller acting straight after the call still observes the transition.
    fn transition(&mut self, now: SystemTime, transient: &str, settled: &str) {
        self.status = transient.to_string();
        self.pending = Some(PendingDbmsStatus {
            due_at: now + TRANSITION_SPAN,
            status: settled.to_string(),
        });
    }
```

and the convention it is meant to follow, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:989-991`:
```
    /// advances it to the instant the filed change fell due. This is the ONE place a
    /// control call of this service files work on an application, so every such call
    /// maintains that field by the same rule whether or not it also moves a status.
```

Test coverage that must stay unchanged: `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/application_lifecycle.rs`, `tests/all/control_call_last_updated.rs`, `tests/all/control_call_discovery_result_carry.rs`, `tests/all/application_status_message_responses.rs` and `tests/all/owed_change_window.rs`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/start_application.rs:207-226` and `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:317-335` side by side: the same four-part step (transient status assignment, `file_pending`, `owed_discovery_status()`, `owed_status_message()`) appears in both, differing only in the two status constants.
2. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:807-815`: `StoredDbms::transition` is the single construction site the crate already uses for exactly this "transient now, settled later" shape on the connected DBMS.
3. Change how a superseded discovery result is carried forward (for example, the `owed_status_message()` read) and observe that two handler files must be edited in step for a start and a stop to keep agreeing.
