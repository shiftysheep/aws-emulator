Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 08d8c4d1d55f81f49caf95cc9c8f384fded1cc39

# ListRecommendedActions' header states "it writes nothing" while the handler under it observes the organization, which locks this service's store and writes

_Filed: 2026-12-29T10:40:24Z_
_Operation: ListRecommendedActions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `08d8c4d1d55f81f49caf95cc9c8f384fded1cc39`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/list_recommended_actions.rs` opens its module doc with a flat claim that the handler performs no write at all: "this handler only reports what [`crate::state::RecommendedActionStore`] holds (the inventory recorded for every account this service holds as enrolled), and it writes nothing."

The `handle` body under that header calls `crate::state::ObservedOrganization::observe(&*self.engine)`. That call's own doc in this same crate describes what it does as "the brief write it makes", and its body takes `state.lock()` and runs `apply_organization_enrollment_configurations(..)` — a `&mut self` pass that assigns `enrollment.organization_rule_mode`, stamps `enrollment.last_updated_timestamp = Some(at)` and records recommended-action inventory entries a later `ListAccounts` or `GetEnrollmentConfiguration` reports.

The write itself is deliberate and argued for in `src/state/observed_organization.rs:32-36` (it was owed whether or not anybody called); what is wrong is this handler's documentation, which denies it. A reader of `list_recommended_actions.rs` is told this operation writes nothing, while the sibling listing over the very same store — `list_recommended_action_summaries.rs`, which makes the identical claim at its line 24 and calls `observe` at its line 264 — is already known to break it. The two sides of one store cannot both stand, and the side the code contradicts is the header.

This handler is NOT one of the six enumerated in the already-filed issue `20261226T092403Z-compute-optimizer-automation-listautomationevents-wrong-behavior--r3` (`list_automation_events.rs`, `get_enrollment_configuration.rs`, `list_organizational_units.rs`, `list_automation_rule_preview.rs`, `list_automation_rule_preview_summaries.rs`, `list_recommended_action_summaries.rs`); that issue's own census even asserts the only two handlers keeping the claim are `list_organization_enrollment_configurations.rs` and `list_tags_for_resource.rs`, which neither call `observe`. `ListRecommendedActions` is a seventh handler that makes the claim and breaks it, and no open or fixed issue names it.

## Evidence

The claim — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/list_recommended_actions.rs:10-14:

```
//! A recommended action is produced by the analysis of an account's resources
//! that its enrollment starts, so no request carries one: this handler only
//! reports what [`crate::state::RecommendedActionStore`] holds (the inventory
//! recorded for every account this service holds as enrolled), and it writes
//! nothing.
```

The write the same handler performs — src/ops/list_recommended_actions.rs:263:

```
        let hierarchy = crate::state::ObservedOrganization::observe(&*self.engine).hierarchy;
```

What that call is documented to do — src/state/observed_organization.rs:59-61:

```
    /// Called BEFORE a handler takes this service's own store lock, like the two
    /// snapshot reads it is built from, so no call holds two stores at once and
    /// the brief write it makes is over before the handler's own guard exists.
```

and what it actually runs — src/state/observed_organization.rs:68-72:

```
        if let Some(state) = service_state(engine) {
            state
                .lock()
                .apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now());
        }
```

The assignment that pass makes — src/state/organization_enrollment.rs:810-814:

```
            if let Some(enrollment) = self.enrollments.get_mut(&account_id) {
                if enrollment.organization_rule_mode.take().is_some() {
                    enrollment.last_updated_timestamp = Some(at);
                    changed = true;
```

The crate also states elsewhere that this pass writes — src/state/organization_enrollment.rs:741-750 (`apply_organization_enrollment_configurations`, `&mut self`, "Answers whether anything CHANGED") — and the sibling summaries listing, which makes the same denial over the same store, is src/ops/list_recommended_action_summaries.rs:24 ("reads what the store holds, and it writes nothing.") beside its own `observe` at src/ops/list_recommended_action_summaries.rs:267.

Test coverage of the write this header denies: tests/all/organization_configuration_reaches_accounts_that_join_later.rs and tests/all/configuration_drops_rule_modes_of_accounts_that_join_later.rs exercise the `observe` write reaching an account that joins a configured node after the put. No test asserts that `ListRecommendedActions` writes nothing.

Scope check against the already-filed sibling issue: 20261226T092403Z-compute-optimizer-automation-listautomationevents-wrong-behavior--r3 enumerates exactly six affected headers and names `list_organization_enrollment_configurations.rs:9` and `list_tags_for_resource.rs:5` as "the only two that keep it"; `list_recommended_actions.rs` appears in neither list.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/list_recommended_actions.rs:10-14 — the module header states the handler "writes nothing".
2. Read the same file's `handle` body at line 263: it calls `crate::state::ObservedOrganization::observe(&*self.engine)`.
3. Follow `observe` to src/state/observed_organization.rs:65-74: it takes `state.lock()` and calls `apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now())`, a `&mut self` method.
4. Follow that method to src/state/organization_enrollment.rs:788-818: it assigns `enrollment.organization_rule_mode` and `enrollment.last_updated_timestamp` for every covered account, and (via `enable_automation_where_configured`) records inventory entries — state a later `ListAccounts` or `GetEnrollmentConfiguration` reports.
5. Compare with src/state/observed_organization.rs:61, which calls that same pass "the brief write it makes", and with src/ops/list_recommended_action_summaries.rs:24 + :267, the sibling that makes the identical claim over the same store.
6. Confirm the existing open issue 20261226T092403Z-compute-optimizer-automation-listautomationevents-wrong-behavior--r3 enumerates six handlers and does not name list_recommended_actions.rs, so this seventh instance is unaddressed.
