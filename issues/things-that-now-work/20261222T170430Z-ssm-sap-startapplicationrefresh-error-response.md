Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: f0535ce8b0052b77db930e007edbd49fa3ca1d77

# The in-flight conflict for a refresh is worded with the clause reserved for calls that MOVE the application's Status, which a refresh does not

_Filed: 2026-12-22T17:04:30Z_
_Operation: StartApplicationRefresh | Class: error-response_

> _Note: this issue was identified against the code base at commit `f0535ce8b0052b77db930e007edbd49fa3ca1d77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ApplicationControl::Refresh` is mapped to `ControlRefusal::Transition("refreshed")`, the refusal form whose own doc comment in the same file says it is for "A call that MOVES the application's own `Status`" and that names the status "because that status is what the work in flight already reports to every reader". `StartApplicationRefresh` does NOT move the application's own `Status` — its handler states so in as many words and files its pending change with `status: application.status.clone()`, and it is one of the two control calls that does NOT go through `application_status_move_available`, the helper documented as "the ONE place" the Status-moving calls decide their refusal.

The consequence is a refusal that quotes a SETTLED status as though it were the transition in flight. With a refresh outstanding the application still reports `ACTIVATED`, so the 409 reads "Application X is ACTIVATED and cannot be refreshed until that completes" — ACTIVATED is not a transient status and is not what the in-flight work reports, which is precisely the property the `Transition` wording exists to express. `UpdateApplicationSettings` and `StartConfigurationChecks`, the other two calls that leave the Status where it is, are correctly mapped to `ControlRefusal::Outstanding`, which names the operation in flight instead.

By the crate's own classification criterion, `Refresh` belongs on the `Outstanding` side with those two.

## Evidence

The criterion, in the enum the mapping feeds — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4341-4351:
```
/// How a refused control call words the work already under way on the application.
enum ControlRefusal {
    /// A call that MOVES the application's own `Status` names the status it is in and the
    /// action it could not take, because that status is what the work in flight already
    /// reports to every reader.
    Transition(&'static str),
    /// A call that leaves the `Status` where it is — the settings an update leaves
    /// outstanding, the runs a check start would file — names the operation in flight
    /// instead, and the clause that operation blocks.
    Outstanding(&'static str),
}
```

The mapping that contradicts it — state.rs:4330-4336:
```
            Self::Start => ControlRefusal::Transition("started"),
            Self::Stop => ControlRefusal::Transition("stopped"),
            Self::Refresh => ControlRefusal::Transition("refreshed"),
            Self::SettingsUpdate => ControlRefusal::Outstanding("its settings cannot be updated"),
```

The rendered clause — state.rs:4379-4383:
```
    Err(conflict(match control.refusal() {
        ControlRefusal::Transition(action) => format!(
            "Application {} is {} and cannot be {action} until that completes",
            application.id, application.status
```

The handler stating that a refresh moves no Status — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/start_application_refresh.rs:231-238:
```
        // `crate::state::StoredApplication::settle` without anything sleeping. The SAP
        // system itself is neither started nor stopped, so the `Status` the application
        // is in is left exactly as it was.
        application.discovery_status = crate::state::DISCOVERY_STATUS_REGISTERING.to_string();
        application.file_pending(
            now,
            crate::state::PendingChange::Status {
                status: application.status.clone(),
```

And the corroborating census in the same crate — state.rs:4463-4465 on `application_status_move_available`: "The ONE place that condition is decided, so every call that moves the application's own `Status` refuses it with the same code and the same sentence" — a helper only `start_application.rs:191` and `stop_application.rs:297` call; `start_application_refresh.rs` does not.

Test coverage: services/service-com-amazonaws-ssmsap-ssmsap/tests/all/application_control_conflict.rs pins the current wording at lines 116-118 (`"Application {application} is {status} and cannot be refreshed until that completes"`) and itself records the mismatch at lines 202-211, where the status a refusal quotes for `InFlight::Refresh` is documented as "the one it already held for a call that moves no status" and is `APPLICATION_STATUS_ACTIVATED`. The test states no reason for giving a non-Status-moving call the Transition clause.

## Steps to Reproduce

1. Register an application in a Region and let the registration settle so it reports Status=ACTIVATED, DiscoveryStatus=SUCCESS.
2. POST /start-application-refresh with that ApplicationId; it is accepted and files a pending change.
3. Within TRANSITION_SPAN, POST /start-application-refresh again for the same ApplicationId.
4. Observe the 409 ConflictException message: "Application <id> is ACTIVATED and cannot be refreshed until that completes" — the Transition clause naming a settled status, although state.rs:4343-4346 reserves that clause for calls whose own transient status is what the in-flight work reports, and start_application_refresh.rs:231-238 leaves the Status untouched.
5. Compare with POST /update-application-settings in the same window, which correctly answers the Outstanding clause ("has an operation in progress and its settings cannot be updated until that operation completes").
