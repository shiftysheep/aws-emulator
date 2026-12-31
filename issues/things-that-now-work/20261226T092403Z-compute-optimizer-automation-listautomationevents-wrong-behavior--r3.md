Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 2dee1cd64d8c2fceca93ea1dacc0febbe6f5dd59

# Six reader handler headers declare "it writes nothing" while the handler under them takes the store lock and writes

_Filed: 2026-12-26T09:24:03Z_
_Operation: ListAutomationEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2dee1cd64d8c2fceca93ea1dacc0febbe6f5dd59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Six of this crate's reporting handlers open their module doc with a flat claim that the operation performs no write at all. Five of them then call `crate::state::ObservedOrganization::observe(&*self.engine)`, whose own doc calls what it does "the brief write it makes" and which locks this service's store and runs `apply_organization_enrollment_configurations(..)` — a `&mut self` method that assigns `enrollment.organization_rule_mode = None`, stamps `enrollment.last_updated_timestamp = Some(at)` and inserts recommended-action inventory entries. `ListAutomationEvents` breaks its own claim twice over: besides `observe`, it passes `&mut guard` into `EventSelection::events_positioned`, which runs `state.events.settle_due(now)` — a write the same module's doc explicitly names ("That is the only write a selection performs").

The writes themselves are deliberate and justified elsewhere in the crate (`src/state/observed_organization.rs:32-36` argues they were owed whether or not anybody called); what is wrong is the handler documentation that denies them. A reader of `list_automation_events.rs` is told the handler writes nothing, and a reader of `get_automation_event.rs` — the sibling per-id reader over the SAME store — is told the opposite about the same `settle` write ("the only write a read makes"). The two statements about one store cannot both stand, and the one that denies the write is the one the code contradicts.

Affected headers, each paired with the write its own handler performs:
- `list_automation_events.rs:11` + `:244` (`observe`) and `:277` (`events_positioned(&mut guard, ..)`)
- `get_enrollment_configuration.rs:11` + `:194` (`observe`)
- `list_organizational_units.rs:9` + `:235` (`observe`)
- `list_automation_rule_preview.rs:9` + `:272` (`observe`)
- `list_automation_rule_preview_summaries.rs:23` + `:275` (`observe`)
- `list_recommended_action_summaries.rs:24` + `:264` (`observe`)

(`list_organization_enrollment_configurations.rs:9` and `list_tags_for_resource.rs:5` make the same claim and are the only two that keep it — neither calls `observe`.)

## Evidence

The claims:

- `src/ops/list_automation_events.rs:11` — `//! nextToken, items: automationEvents)`. A REPORTING operation: it writes nothing.`
- `src/ops/get_enrollment_configuration.rs:11` — `//! Automation for it. `@readonly`: it stores nothing.`
- `src/ops/list_organizational_units.rs:9` — `//! member accounts" beneath it. `@readonly`: it stores nothing.`
- `src/ops/list_automation_rule_preview.rs:9` — ``//! `@readonly`, so this handler writes NOTHING: the inventory it reports over is the``
- `src/ops/list_automation_rule_preview_summaries.rs:23` — same sentence
- `src/ops/list_recommended_action_summaries.rs:24` — `//! reads what the store holds, and it writes nothing.`

The writes those same handlers perform:

- `src/ops/list_automation_events.rs:244` — `let hierarchy = crate::state::ObservedOrganization::observe(&*self.engine).hierarchy;`
- `src/state/observed_organization.rs:59-61` — `/// Called BEFORE a handler takes this service's own store lock, like the two` / `/// snapshot reads it is built from, so no call holds two stores at once and` / `/// the brief write it makes is over before the handler's own guard exists.`
- `src/state/observed_organization.rs:68-72` —
```
        if let Some(state) = service_state(engine) {
            state
                .lock()
                .apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now());
        }
```
- `src/state/organization_enrollment.rs:810-814` (what that call assigns) —
```
            if let Some(enrollment) = self.enrollments.get_mut(&account_id) {
                if enrollment.organization_rule_mode.take().is_some() {
                    enrollment.last_updated_timestamp = Some(at);
                    changed = true;
```
- `src/ops/list_automation_events.rs:276-278` — `selection` / `.events_positioned(&mut guard, &hierarchy, now)` — and `src/state/event_selection.rs:224` — `state.events.settle_due(now);`, whose doc at `src/state/event_selection.rs:200-201` reads `/// store agrees about each event's status and a status filter selects on` / `/// the current one. That is the only write a selection performs, and it was` / `/// owed at `now` whether or not anybody read.`

The sibling that says the opposite about the same store:

- `src/ops/get_automation_event.rs:213-216` — `// also materialises the status transition the clock already owed the` / `// event — the only write a read makes, due at the event's stored instant` / `// whether or not anybody called, so nothing here is advanced BECAUSE the` / `// event was read.`

Test coverage of the writes these headers deny: `tests/all/organization_configuration_reaches_accounts_that_join_later.rs` (the `observe` write reaching an account that joins a configured node after the put), `tests/all/automation_event_completion.rs` and `tests/all/event_window_floor.rs` (the `settle_due` write a listing performs). No test asserts that any of the six operations writes nothing.

## Steps to Reproduce

1. Read `src/ops/list_automation_events.rs:11`: the header states "A REPORTING operation: it writes nothing."
2. Read the same file's `handle` body at line 244 and line 277: it calls `crate::state::ObservedOrganization::observe(&*self.engine)` and then `selection.events_positioned(&mut guard, &hierarchy, now)`.
3. Follow `observe` to `src/state/observed_organization.rs:68-72`: it takes `state.lock()` and calls `apply_organization_enrollment_configurations(..)`, which at `src/state/organization_enrollment.rs:811-813` assigns `enrollment.organization_rule_mode` and `enrollment.last_updated_timestamp` — state a later `ListAccounts` or `GetEnrollmentConfiguration` reports.
4. Follow `events_positioned` to `src/state/event_selection.rs:224`: `state.events.settle_due(now)` mutates every stored event whose transition is due.
5. Compare with `src/ops/get_automation_event.rs:213-216`, which documents that same `settle` as "the only write a read makes" — the opposite of the ListAutomationEvents header.
6. Repeat for the five sibling headers listed in the description, each of which calls `ObservedOrganization::observe` at the cited line.
