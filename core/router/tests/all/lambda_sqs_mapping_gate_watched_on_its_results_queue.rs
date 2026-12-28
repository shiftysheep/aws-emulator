// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: `Enabled` as the delivery gate of an Amazon SQS event source mapping, watched on
//! a second queue the handler forwards to — a mapping reporting `Enabled` receiving from its queue
//! and invoking its function with a `Records` batch of at most `BatchSize` entries, the same
//! mapping reporting `Disabled` taking nothing off the queue so every message sent meanwhile stays
//! waiting for a client's own `ReceiveMessage`, and enabled again handing exactly those withheld
//! messages over — driven against the emulator a customer starts, over its own TLS front door.
//!
//! Who holds that gate now: the Lambda crate's own
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/event_source_mapping_pause_and_resume_delivery.rs`,
//! on a router assembled inside the test process — the same holder the sibling husk
//! [`crate::lambda_sqs_mapping_enabled_gate_on_a_started_emulator`] names for the same rule, this
//! file having been the second started-binary driving of it beside that one.
//!
//! What is knowingly given up: the gate watched through a long-polling consumer of a downstream
//! queue over a real socket. The emulator is still built, booted and served on every submit by the
//! merge gate's own boot-and-serve check, and the started-binary suites that remain in this
//! directory still drive signed traffic through that front door.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A
//! started-binary suite is the most expensive shape of suite in this directory, so it is where
//! that reach is bought most cheaply, which is exactly the trade the sibling husks of this
//! directory already made. It asserts nothing, on purpose; the next change that can delete a path
//! should remove the file.
