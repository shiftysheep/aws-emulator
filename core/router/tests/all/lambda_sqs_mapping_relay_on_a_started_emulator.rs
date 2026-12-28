// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the whole Amazon SQS -> AWS Lambda -> Amazon SQS relay wired by hand — a
//! mapping reporting `Enabled` receiving from its queue on its own, invoking the mapped function
//! with the `Records` envelope so the handler's downstream write really happens, and polling no
//! more from the instant `DeleteEventSourceMapping` is accepted.
//!
//! Who holds that chain now: the AWS Lambda crate's own
//! `tests/all/event_source_mapping_pause_and_resume_delivery.rs`, which states the `Enabled`
//! gate and spans the pause, the withholding and the resumed delivery,
//! `tests/all/queue_mapping_relay_under_its_written_role.rs`, which drives the whole
//! queue -> function -> queue relay under a role written through IAM, and
//! `tests/all/sqs_event_source_delete_stops_polling.rs`, which tables what a delete stops —
//! all three on a router assembled in the test process, where that crate's own target mounts
//! Amazon SQS, IAM and Lambda together. (The sibling husk
//! `lambda_sqs_mapping_enabled_gate_on_a_started_emulator` this note used to point at was
//! retired for the same reason as this one, so the chain of ownership is named at its live
//! holders instead.)
//!
//! What is knowingly given up: the second downstream shape (a queue rather than a bucket) of the
//! same relay on the started binary. The emulator is still built, booted and served on every
//! submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
