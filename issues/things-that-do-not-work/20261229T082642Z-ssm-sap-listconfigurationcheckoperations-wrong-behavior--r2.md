Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 74d9c0bc98c9d46c7eea8378b546f14e46862b38

# The existing_application census is stated twice with disagreeing predicates, and the crate's own handlers match neither

_Filed: 2026-12-29T08:26:42Z_
_Operation: ListConfigurationCheckOperations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `74d9c0bc98c9d46c7eea8378b546f14e46862b38`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegionState::existing_application` is documented as "the ONE place the 404 family answers that condition from", and the crate states WHICH calls reach it twice, in two different sentences that do not agree with each other — and neither agrees with the handlers.

`listed_applications`' doc says the helper is asked by "the calls whose `ApplicationId` is required" (no further qualifier). That predicate is false for four of the ten operations whose `ApplicationId` is modelled `@required`: `DeregisterApplication` and `GetComponent` ask `registered_application` (the 400 family) instead, `ListOperations` builds `application_does_not_exist` itself, and `RegisterApplication` asks neither (an absent application is its normal case).

`existing_application`'s own doc narrows the predicate to "every call whose `ApplicationId` is REQUIRED and that models a `ResourceNotFoundException`" and then enumerates "the control calls, the settings update, the configuration-check start and the application-scoped listings" — six calls. That enumeration is exactly what the handlers do, but the predicate above it still admits a seventh: `RegisterApplication` has a `@required` `ApplicationId` AND declares `ResourceNotFoundException` (HTTP 404), and it must NOT resolve the id through this helper — doing so would turn every successful registration into a 404.

So the crate carries two mutually inconsistent statements of one census, the looser of which invites a maintainer to wire `RegisterApplication`, `DeregisterApplication`, `GetComponent` or `ListOperations` through `existing_application` and silently change the status and error shape those four answer an unknown application with. The enumeration (six calls) is the one the code implements; the two predicates around it are what the code contradicts.

## Evidence

Census statement #1 — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2492-2495 (doc of `listed_applications`):
```
    /// applications such a listing reaches, and the id it narrows to is resolved and
    /// refused by the one place the 404 family answers that condition from
    /// ([`Self::existing_application`]), which the calls whose `ApplicationId` is required
    /// ask directly. Each handler lifts the refusal into its own modelled error variant.
```

Census statement #2 — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2520-2525 (doc of `existing_application`):
```
    /// The ONE place the 404 family answers that condition from: the lookup is this
    /// partition's own `ApplicationId` map and the refusal is worded once, so every call
    /// whose `ApplicationId` is REQUIRED and that models a `ResourceNotFoundException` —
    /// the control calls, the settings update, the configuration-check start and the
    /// application-scoped listings — decides and words it identically, and the
    /// optionally-scoped listings reach it through [`Self::listed_applications`], which
```

Counterexamples in this crate, all with a `@required` `ApplicationId`:

- services/service-com-amazonaws-ssmsap-ssmsap/src/ops/register_application.rs:283-294 — asks neither helper; a known id is a `ConflictException`:
```
        if state
            .region(&region)
            .applications
            .contains_key(&input.application_id)
        {
            return Err(RegisterApplicationErrorModeled::ConflictException(
```
  and it DOES model the 404 the predicate keys on — OPERATIONS.md:177-179: "`ApplicationId` (string, len 1..60, pattern ^[\w\d\.-]+$, required)" / "**Errors:** `ConflictException (HTTP 409)`, `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ValidationException (HTTP 400)`".

- services/service-com-amazonaws-ssmsap-ssmsap/src/ops/deregister_application.rs:166-169:
```
        state
            .region(&region)
            .registered_application(&input.application_id)
            .map_err(DeregisterApplicationErrorModeled::ValidationException)?;
```

- services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_component.rs:171-173:
```
        let application = region_state
            .registered_application(&input.application_id)
            .map_err(GetComponentErrorModeled::ValidationException)?;
```

- services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operations.rs:187-192:
```
        if !region_state.applications.contains_key(&input.application_id) {
            return Err(ListOperationsErrorModeled::ValidationException(
                crate::state::application_does_not_exist(&input.application_id),
            )
            .into());
        }
```

The six calls the enumeration names are the only direct callers (grep of `src/`): ops/list_configuration_check_operations.rs:210, ops/start_application.rs:177, ops/start_application_refresh.rs:198, ops/start_configuration_checks.rs:196, ops/stop_application.rs:282, ops/update_application_settings.rs:249 — plus state.rs:2511 for the optionally-scoped listings.

Test coverage of the behaviour the enumeration describes: tests/all/application_scoped_listing.rs ("Both operations resolve that scope through the one place this crate holds the rule ... `RegionState::listed_applications`") and tests/all/application_reference_refusals.rs / not_found_error_families.rs for the 400-family calls.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2492-2495 — the helper is asked by "the calls whose `ApplicationId` is required".
2. Read state.rs:2520-2525 — the same helper is asked by "every call whose `ApplicationId` is REQUIRED and that models a `ResourceNotFoundException`", enumerated as six calls.
3. List the operations whose `ApplicationId` is `@required` from OPERATIONS.md: DeregisterApplication, GetComponent, ListConfigurationCheckOperations, ListOperations, RegisterApplication, StartApplication, StartApplicationRefresh, StartConfigurationChecks, StopApplication, UpdateApplicationSettings.
4. grep for `existing_application(` under src/ops — only six of the ten appear; DeregisterApplication, GetComponent, ListOperations and RegisterApplication do not.
5. Check RegisterApplication against predicate #2: its `ApplicationId` is `@required` and it declares `ResourceNotFoundException`, yet it must not resolve the id through the helper — so the predicate admits a call the code deliberately excludes.
