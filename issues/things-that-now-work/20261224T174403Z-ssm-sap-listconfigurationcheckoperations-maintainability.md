Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 63705d524dc7028843fa12953e9adb42af1afd9a

# The 404-family "this Region holds no application of that id" refusal is open-coded in six handlers beside the one place that decides and words it

_Filed: 2026-12-24T17:44:03Z_
_Operation: ListConfigurationCheckOperations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `63705d524dc7028843fa12953e9adb42af1afd9a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate factors each cross-handler rule about a named application into exactly one place on `RegionState`, and each handler only lifts the refusal into its own modelled error variant: `registered_application` for the 400 family, `listed_applications` for the 404 family, `registration_complete`, `application_control_available` and `application_status_move_available` for the three preconditions. `listed_applications` performs the whole 404-family rule — look the `ApplicationId` up in this Region's `applications`, and on a miss build `not_found(application_not_found_message(id))` — and `ListComponents` and `ListDatabases` ask it.

Six other handlers implement that identical rule in their own bodies instead: `ListConfigurationCheckOperations`, `StartApplication`, `StopApplication` (in `record_stop`), `StartApplicationRefresh`, `UpdateApplicationSettings` and `StartConfigurationChecks`. Each one re-does the map lookup and re-builds the same 404 refusal from the same two state helpers. `ListConfigurationCheckOperations` is the plainest case: it is an application-scoped LISTING like the two that ask, it needs nothing but existence (so no clone), and its copy is `listed_applications(Some(id))` spelled out inline.

Because there are seven decision sites for one rule, they can drift: any one of them could change the message it builds, the error family it classifies the condition as, or the lookup it makes, without the others following. The precedent for collapsing exactly this duplication is already in this crate's history — a fixed issue collapsed the 400-family copy out of three handlers into `registered_application`, and another collapsed the 404-family copy out of `ListComponents`/`ListDatabases` into `listed_applications`; the six required-`ApplicationId` handlers were left behind by that second one.

The fix is a sibling of `listed_applications` on `RegionState` returning `Result<&StoredApplication, ResourceNotFoundException>` for a request whose `ApplicationId` is required, with each handler lifting it into its own variant (and `.cloned()`-ing where it needs an owned record). Every status, error shape and message stays byte-identical, so no response and no existing test changes.

## Evidence

The ONE place the rule lives — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2503-2517`:
```
    pub fn listed_applications(
        &self,
        application_id: Option<&str>,
    ) -> Result<Vec<&StoredApplication>, ResourceNotFoundException> {
        match application_id {
            Some(application_id) => {
                let application = self
                    .applications
                    .get(application_id)
                    .ok_or_else(|| not_found(application_not_found_message(application_id)))?;
```
and the convention it states — `src/state.rs:2489-2497`: "This is the scoping every optionally-application-scoped listing of this service shares ... so ONE rule decides which applications such a listing reaches and how it refuses an id that reaches none, and each handler lifts the refusal into its own modelled error variant. The same convention [`validate_filters`] holds for the filter rule, [`application_control_available`] for the control gate and [`Self::registered_application`] for the same id rule at the 400 family: the rule lives here, the error channel stays the handler's."

Restated from the other side — `src/state.rs:2523-2526`: "The same convention [`Self::listed_applications`] holds for the 404 family: ONE rule decides whether an `ApplicationId` names an application registered here and ONE place words the refusal, while the error channel stays the handler's".

The two handlers that DO ask it — `src/ops/list_components.rs:178-180`:
```
        let applications: Vec<&crate::state::StoredApplication> = region_state
            .listed_applications(input.application_id.as_deref())
            .map_err(ListComponentsErrorModeled::ResourceNotFoundException)?;
```
`src/ops/list_databases.rs:171-173`:
```
        let applications: Vec<&crate::state::StoredApplication> = region_state
            .listed_applications(input.application_id.as_deref())
            .map_err(ListDatabasesErrorModeled::ResourceNotFoundException)?;
```

Copy 1 — `src/ops/list_configuration_check_operations.rs:205-214`:
```
        if !region_state.applications.contains_key(&input.application_id) {
            return Err(
                ListConfigurationCheckOperationsErrorModeled::ResourceNotFoundException(
                    crate::state::not_found(crate::state::application_not_found_message(
                        &input.application_id,
                    )),
                )
                .into(),
            );
        }
```
Copy 2 — `src/ops/start_application.rs:171-183`:
```
        let Some(mut application) = state
            .region(&region)
            .applications
            .get(&input.application_id)
            .cloned()
        else {
            return Err(StartApplicationErrorModeled::ResourceNotFoundException(
                crate::state::not_found(crate::state::application_not_found_message(
                    &input.application_id,
                )),
            )
            .into());
        };
```
Copy 3 — `src/ops/stop_application.rs:276-288` (same block, `StopApplicationErrorModeled::ResourceNotFoundException`).
Copy 4 — `src/ops/start_application_refresh.rs:192-206` (same block, `StartApplicationRefreshErrorModeled::ResourceNotFoundException`).
Copy 5 — `src/ops/update_application_settings.rs:237-251` (same block, `UpdateApplicationSettingsErrorModeled::ResourceNotFoundException`).
Copy 6 — `src/ops/start_configuration_checks.rs:190-204` (same block, `StartConfigurationChecksErrorModeled::ResourceNotFoundException`).

Test coverage that pins every copy's response, so a dedup must keep them byte-identical: `tests/all/application_reference_refusals.rs:71-73` builds the one expected sentence (`format!("Application {reference} doesn't exist.")`) and its module doc at `:8-17` states the rule is asked "by EVERY operation the model gives an `ApplicationId`", with `the_census_spans_every_operation_the_model_gives_an_application_id` reading that operation set off the shipped model; plus `tests/all/application_refresh.rs:490`, `tests/all/application_scoped_listing.rs:67`, `tests/all/component_listing.rs:575`, `tests/all/deregistration_window.rs:83`, `tests/all/region_scoping.rs:86` and `tests/all/request_shape_refusal_order.rs:359`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2503` and read `listed_applications`: it is the one place that looks an `ApplicationId` up in this Region's `applications` and builds `not_found(application_not_found_message(id))` for a miss, and its doc at :2489-2497 (echoed at :2523-2526) states that ONE rule decides that condition while the error channel stays the handler's.
2. Open `src/ops/list_components.rs:178` and `src/ops/list_databases.rs:171` and see both listings ask that one place.
3. Open `src/ops/list_configuration_check_operations.rs:205`, `src/ops/start_application.rs:171`, `src/ops/stop_application.rs:276`, `src/ops/start_application_refresh.rs:192`, `src/ops/update_application_settings.rs:237` and `src/ops/start_configuration_checks.rs:190` side by side: each re-does the same `applications` lookup and re-builds the same `not_found(application_not_found_message(&input.application_id))` refusal — seven decision sites for one rule.
4. Change the message template at `src/state.rs:4247` (`application_not_found_message`) or the error family in any ONE of the six inline copies and note nothing in the crate forces the other six sites to agree.
5. Run `cargo test -p service-com-amazonaws-ssmsap-ssmsap` and observe `tests/all/application_reference_refusals.rs` asserting the same 404 sentence for every operation the model gives an `ApplicationId`, so collapsing the copies behind one helper must leave every response unchanged.
