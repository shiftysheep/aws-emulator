// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of a partition the OWNING crate pins
//! over the same workload, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: one thousand-event custom-bus workload published from twelve signed clients at
//! once, fanned out to rules of the four matcher families (`prefix`, a `numeric` range, a plain
//! `detail-type` list and the `anything-but` complement of the prefix), each with its own Amazon
//! SQS queue target whose policy admits the delivery only under the `aws:SourceArn` condition a
//! fan-out subscriber scopes it by, with every queue already holding messages of its own before
//! the workload started.
//!
//! Who holds that rule now, over the same thousand-event workload, the same twenty tenants, the
//! same four families and the same `ArnLike` `aws:SourceArn`-scoped queue policies, asserting the
//! same exact id sets and the same complementary pair:
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/bulk_fan_out.rs`, in the crate
//! that owns the bus — on a bus named with a DOT, the pattern language's own field-path separator,
//! which this file did not drive — beside that crate's `tests/all/bulk_profile.rs`, which holds
//! what ONE queue receives when a request hands it more messages than a single batched send
//! carries. The same four families over the same bus and the same scoped policy are driven on the
//! STARTED binary by [`crate::events_custom_bus_fan_out_drained_by_long_polling_subscribers`],
//! which adds what a watching consumer sees.
//!
//! What is knowingly given up, stated plainly: that one partition read with every subscriber
//! queue PRE-LOADED. Nothing bounds an Amazon SQS queue by what it has already accepted — a
//! queue's depth is bounded only by the in-flight quota that service publishes — so the property
//! belongs to that service rather than to this fan-out, and the emulator is still built, booted
//! and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so a second driving of a partition the owning crate already
//! holds at the same scale is where that reach is bought most cheaply, which is exactly the trade
//! the sibling husks of this directory already made (`custom_bus_fan_out_across_matcher_families`,
//! `zz_bulk_profile`, `zzz_fanout_latency_probe`). It asserts nothing, on purpose; the next change
//! that can delete a path should remove the file.
