// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: WHICH queue an Amazon SQS event source mapping consumes — a mapping reporting
//! `Enabled` receiving from exactly the one event source its `EventSourceArn` names and invoking
//! its function with THAT queue's records, while the messages of every other queue the account
//! holds stay where they were sent, never delivered and still receivable by a client — driven
//! against the emulator a customer starts, over its own TLS front door.
//!
//! Who holds that rule now: the Lambda crate's own
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/event_source_mapping_source_selection.rs`,
//! which states the same sentence from the same `CreateEventSourceMapping` documentation and
//! spans it over its own table, reading WHICH records reached the function out of the function's
//! own run rather than inferring it; its sibling `sqs_event_source_poller_is_the_mappings_own.rs`
//! reads the same wiring from the poller's end. Both drive routers assembled inside the test
//! process.
//!
//! What is knowingly given up: that rule driven over a real socket with the front door's request
//! authentication and TLS in front of it. The emulator is still built, booted and served on every
//! submit by the merge gate's own boot-and-serve check, and the started-binary suites that remain
//! in this directory still drive signed traffic through that front door.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A
//! started-binary suite is the most expensive shape of suite in this directory, so it is where
//! that reach is bought most cheaply, which is exactly the trade the sibling husks of this
//! directory already made (`lambda_sqs_mapping_enabled_gate_on_a_started_emulator`,
//! `lambda_sqs_mapping_relay_on_a_started_emulator`,
//! `lambda_sqs_mapping_delete_stops_polling_on_an_authenticating_router`). It asserts nothing, on
//! purpose; the next change that can delete a path should remove the file.
