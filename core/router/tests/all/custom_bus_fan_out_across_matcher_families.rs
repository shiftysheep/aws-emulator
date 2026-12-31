// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a fan-out drive whose rule its siblings pin, kept only
//! because it cannot be deleted.
//!
//! It fanned one event space out of a custom bus to rules of four matcher families
//! (`prefix`, a `numeric` range, a plain `detail-type` list and the `anything-but`
//! complement of the prefix), each with its own Amazon SQS queue target, over the assembled
//! router with signatures verified. Every rule it pinned is pinned beside it: the owning crate's
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/bulk_fan_out.rs` holds the
//! same four-family partition over a thousand events in process — on a bus named with a DOT, the
//! character this suite drove the pattern language's own field-path separator for, and with each
//! queue admitting the send only under the `aws:SourceArn` condition a subscriber of one bus
//! scopes its policy by — and that crate's
//! `tests/all/fan_out_warm_up_barrier.rs` holds the gate that one request carrying two
//! complementary entries makes every one of the four queues yield a message;
//! [`crate::events_custom_bus_fan_out_drained_by_long_polling_subscribers`] drives the same four
//! families on the emulator a customer STARTS.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second, weaker driving of a partition two other suites already hold is where that reach was
//! bought most cheaply. `automod` compiles every file beside it, so this one is still
//! declared; it asserts nothing, on purpose.
