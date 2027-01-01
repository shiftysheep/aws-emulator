Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 4523b3c80102976847cbb5646732df1d617752a1

# ListAutomationEventSteps' header says it reports the steps "recorded when the event was started", while a rollback appends steps the same listing then reports

_Filed: 2026-12-30T23:11:34Z_
_Operation: ListAutomationEventSteps | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4523b3c80102976847cbb5646732df1d617752a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler's module header states what the listing reports as a closed set fixed at start time: the event's steps are "the sequence its event type performs, recorded when the event was started". The crate contradicts that in two places it owns. `StoredEvent::begin_rollback` — the write `RollbackAutomationEvent` performs — APPENDS a second run's steps to the same `steps` vector after the event was started, and its own doc says so explicitly ("a reader sees the whole history of the event in the order it happened"). The handler then pages exactly that vector (`event.steps`), so after a rollback it reports steps that were NOT recorded when the event was started. The crate's own test asserts this: it expects `ListAutomationEventSteps` to report `row.forward_steps + row.rollback_steps`.

The behaviour (appending the rollback's steps and reporting them) is the one the rest of the crate and its tests agree on; what is wrong is the handler documentation that denies it. A reader of `list_automation_event_steps.rs` is told the step list is whatever was recorded at start, and a reader of `state.rs` is told the same list grows with every run of the event — the two statements about one stored field cannot both stand, and the one the code contradicts is the handler header.

## Evidence

The claim:

- `src/ops/list_automation_event_steps.rs:5-9` —
```
//! Reports the steps of ONE automation event, paged, out of this service's
//! store: the event is resolved by `eventId`, and its steps — the sequence its
//! event type performs, recorded when the event was started — are projected in
//! that order. Nothing in the response is built from the request beyond the
//! event the request names.
```

What the handler actually pages — the live `steps` vector, not a snapshot taken at start:

- `src/ops/list_automation_event_steps.rs:241-249` —
```
        let served: Option<(Vec<AutomationEventStep>, Option<String>)> = crate::state::resume_page(
            event
                .steps
                .iter()
                .map(|step| step.to_automation_event_step(&event.event_id)),
            offset,
            page_size,
            query_fingerprint,
        );
```

The write that grows that vector after the event was started, and the sibling doc that says the opposite of the header:

- `src/state.rs:2321-2326` — `/// [`EVENT_SETTLEMENT_DELAY`] later. The rollback's steps` / `/// ([`rollback_step_types_for_event_type`]) are APPENDED to the ones the` / `/// forward run performed, with the first of them running and every later one` / `/// queued, so a reader sees the whole history of the event in the order it` / `/// happened and the forward steps keep the timestamps they were stamped` / `/// with.`
- `src/state.rs:2327-2332` —
```
    pub fn begin_rollback(&mut self, at: SystemTime) {
        let first_step = self.steps.len();
        let started_at = ::aws_smithy_types::DateTime::from(at);
        let step_types = rollback_step_types_for_event_type(&self.event_type);
        for (offset, step_type) in step_types.iter().enumerate() {
            self.steps.push(StoredStep {
```
- `src/ops/rollback_automation_event.rs:319` — `event.begin_rollback(now);`

Test coverage of the behaviour the header denies:

- `tests/all/automation_event_rollback.rs:289-297` —
```
        // The rollback's steps are APPENDED to the ones the automation
        // performed: the forward steps stay terminal and the first rollback step
        // is the one the event is on.
        let steps = listed_steps(&router, event_id, case).await;
        assert_eq!(
            steps.len(),
            row.forward_steps + row.rollback_steps,
            "case {case:?}: expected the forward steps plus the rollback's, got {steps:?}"
        );
```
  where `listed_steps` is `tests/all/automation_event_rollback.rs:129-133` — `/// The steps `ListAutomationEventSteps` reports for `event_id`, in page order.` / `async fn listed_steps(..)` driving `"ListAutomationEventSteps"`.

No test asserts that the listing reports only the steps recorded at start.

## Steps to Reproduce

1. Read `src/ops/list_automation_event_steps.rs:5-9`: the header states the listing projects the event's steps as "recorded when the event was started".
2. Read the same file's `handle` body at lines 241-249: it pages `event.steps` as the store holds them at call time, with no snapshot of the start-time sequence.
3. Follow `RollbackAutomationEvent` to `src/ops/rollback_automation_event.rs:319` (`event.begin_rollback(now)`) and then to `src/state.rs:2327-2332`, where `begin_rollback` pushes further `StoredStep`s onto the same `steps` vector after the event was started.
4. Compare with `src/state.rs:2321-2326`, which documents those pushes as giving "a reader ... the whole history of the event" — the opposite of the handler header's claim.
5. Run the crate's own check at `tests/all/automation_event_rollback.rs:289-297`: `ListAutomationEventSteps` is asserted to report `forward_steps + rollback_steps`, i.e. steps recorded by the rollback and not at start.
