// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a matcher its
//! siblings already pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a rule of the account's DEFAULT bus whose `EventPattern` filters on a member of
//! `detail` matching a published event only when every member of the pattern matches, the whole
//! envelope reaching the queue target whose own `Policy` grants `events.amazonaws.com`
//! `sqs:SendMessage`, and nothing reaching it for an event the pattern rejects, a `DISABLED`
//! rule or a grant scoped to another rule — driven against the built binary with signed calls.
//!
//! Who holds that matcher now:
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/nested_content_matcher_queue_delivery.rs`,
//! which pins it in process, and the started-binary suite of the same arm that remains beside
//! this file, [`crate::events_custom_bus_delivery_for_a_long_polling_consumer`], which drives a
//! custom bus.
//!
//! What is knowingly given up: the DEFAULT bus leg of that arm on the started binary. The bus
//! itself is the same resource in both, the started configuration of the delivery stays covered
//! by the suite named above, and the emulator is still built, booted and served on every
//! submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
