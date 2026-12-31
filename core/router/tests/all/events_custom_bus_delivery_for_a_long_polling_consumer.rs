// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of two rules the OWNING crate pins,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held, read by a LONG-POLLING consumer of a custom event bus's Amazon SQS targets on
//! the emulator a customer STARTS: that a rule is evaluated only while its `State` is not
//! `DISABLED`, with a hand-over the target's own documents refuse parked on the queue
//! `Targets[].DeadLetterConfig.Arn` names; and that `PutEvents.Entries`, modelled
//! `@length(min: 1, max: 10)`, is refused as a WHOLE past that bound while a request inside it is
//! accepted with one `EventId` per entry and every entry reaches the target of the rule that
//! matched it.
//!
//! Who holds those rules now, each over a wider table, in the crate that owns the bus — which is
//! where this file's own header already pointed:
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/rule_state_gates_evaluation_and_dead_lettering.rs`
//! for the state gate and the dead-lettering, and that crate's
//! `tests/all/put_events_entry_count_limit.rs` and
//! `tests/all/put_events_entry_bound_is_request_scoped.rs` for the entry bound. The axis this file
//! alone added beside them — a consumer reading the queues over a socket from the started binary
//! with the WAIT a long-polling consumer names on the request — is driven on that same started
//! binary, over the same four matcher families and with the same scoped queue policies, by
//! [`crate::events_custom_bus_fan_out_drained_by_long_polling_subscribers`], whose rows assert
//! that the first look at a queue naming the longest wait the member admits is answered well
//! inside it and that a drain takes no more looks than the messages it was handed.
//!
//! What is knowingly given up, stated plainly: the FORM of the consumer's wait (none at all and a
//! zero beside the five seconds) read on the started binary for these two rules in particular.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so a second driving of rules the owning crate already holds
//! is where that reach is bought most cheaply, which is exactly the trade the sibling husks of
//! this directory already made (`events_put_events_entry_bound_delivery`,
//! `events_rule_state_arm_on_a_started_emulator`). It asserts nothing, on purpose; the next change
//! that can delete a path should remove the file.
