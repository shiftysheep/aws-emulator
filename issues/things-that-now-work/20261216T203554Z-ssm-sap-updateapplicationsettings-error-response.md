Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# UpdateApplicationSettings answers the in-flight conflict instead of the one documented registration precondition sentence while a registration is still under way

_Filed: 2026-12-16T20:35:54Z_
_Operation: UpdateApplicationSettings | Class: error-response_

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three operations of this crate carry the same precondition — the application's registration must have completed successfully — and the crate states, at the one place that refusal is built, that all of them answer it with the same code and the same sentence. Two of the three (`StartApplicationRefresh`, `StartConfigurationChecks`) ask `crate::state::registration_complete` BEFORE the in-flight gate `crate::state::application_control_available`; `UpdateApplicationSettings` asks the two in the opposite order.

For an application whose registration is still UNDER WAY (`status == REGISTERING`, `pending == Some(..)`, `discovery_completed == false` — a registration that has by definition not completed successfully) the order decides which refusal the caller reads:

- `StartApplicationRefresh` / `StartConfigurationChecks` reach `registration_complete` first and answer 409 with `NOT_REGISTERED_SUCCESSFULLY_MESSAGE` ("The specified application has not been registered successfully").
- `UpdateApplicationSettings` reaches `application_control_available` first and answers 409 with "Application <id> has an operation in progress and its settings cannot be updated until that operation completes" — `registration_complete` is never reached for that application at all.

So for one and the same application state the three calls that carry one precondition answer it in two different ways, which is exactly what the helper's own documentation says cannot happen. (Note for the reviewer: `registration_complete`'s own doc at state.rs:4344 says the ordering "stays the handler's decision" — the two doc sentences in the same file disagree, and the code follows the permissive one while the construction-site doc and the integration suite's stated rule both assert uniformity.)

## Evidence

The rule, at the one construction site — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4321-4331:
```
/// The modelled `ConflictException` (HTTP 409) a call is refused with when the
/// registration of the application it names has not completed successfully.
///
/// The ONE construction site for that refusal, so every call that has this precondition
/// reports the same code and the same sentence ([`NOT_REGISTERED_SUCCESSFULLY_MESSAGE`]),
/// and it is decided by the application's registration outcome alone — never by what else
/// is in flight — so concurrent callers are all refused the same way whatever order they
/// arrive in.
pub fn not_registered_successfully() -> ConflictException {
```

The two siblings ask it FIRST — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/start_application_refresh.rs:208-215:
```
        // A refresh RE-RUNS the discovery of an application the service already
        // discovered, so an application whose registration has not completed
        // successfully has nothing to re-discover: it is refused with the modelled
        // `ConflictException` ... Asked BEFORE the in-flight gate, so concurrent callers are all
        // refused the same way whatever order they arrive in.
        crate::state::registration_complete(&application)
            .map_err(StartApplicationRefreshErrorModeled::ConflictException)?;
```
and services/service-com-amazonaws-ssmsap-ssmsap/src/ops/start_configuration_checks.rs:213-214:
```
        crate::state::registration_complete(&application)
            .map_err(StartConfigurationChecksErrorModeled::ConflictException)?;
```

The handler under review asks it LAST — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/update_application_settings.rs:259-285:
```
        crate::state::application_control_available(
            &application,
            crate::state::ApplicationControl::SettingsUpdate,
        )
        .map_err(UpdateApplicationSettingsErrorModeled::ConflictException)?;
...
        crate::state::registration_complete(&application)
            .map_err(UpdateApplicationSettingsErrorModeled::ConflictException)?;
```

What the first gate answers in that window — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4287-4304:
```
    if application.pending.is_none() {
        return Ok(());
    }
    if control == ApplicationControl::Stop
        && application.status == APPLICATION_STATUS_REGISTERING
    {
        return Ok(());
    }
    Err(conflict(match control.refusal() {
...
        ControlRefusal::Outstanding(clause) => format!(
            "Application {} has an operation in progress and {clause} until that \
             operation completes",
```
(`ApplicationControl::SettingsUpdate => ControlRefusal::Outstanding("its settings cannot be updated")`, state.rs:4249.)

Test coverage: services/service-com-amazonaws-ssmsap-ssmsap/tests/all/registration_complete_gate.rs:19-20 states the rule — "One decision, so the three calls that carry it cannot answer one application's registration outcome in three different ways" — but every row waits for the registration to SETTLE first (line 277: `wait_until(&emulator, case, row.failed_id, APPLICATION_STATUS_FAILED).await;`), so the REGISTERING window where the three diverge is not exercised by any suite in `tests/all/`.

## Steps to Reproduce

1. Register an application (POST /register-application) and do NOT wait for the registration to settle — within `crate::state::TRANSITION_SPAN` (3s) the application is `REGISTERING` with `pending == Some(..)` and `discovery_completed == false`.
2. POST /start-application-refresh with that ApplicationId: observe 409 ConflictException with message "The specified application has not been registered successfully".
3. POST /start-configuration-checks with that ApplicationId: observe the same 409 and the same message.
4. POST /update-application-settings with that ApplicationId and e.g. a `Backint` configuration: observe 409 ConflictException with "Application <id> has an operation in progress and its settings cannot be updated until that operation completes" instead — the sentence `not_registered_successfully()` documents as the one every call with this precondition reports.
