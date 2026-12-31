// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the `PutEvents` entry bound, kept only
//! because it cannot be deleted.
//!
//! It drove `PutEvents.Entries`' modelled `@length(min: 1, max: 10)` — a request past the bound
//! refused as a WHOLE, a request of exactly ten accepted with every entry reaching the SQS
//! target of the rule that matched it — over the assembled router with signatures verified. Both
//! halves are pinned beside it, each over a wider table: the owning crate's
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/put_events_entry_count_limit.rs`
//! and `tests/all/put_events_entry_bound_is_request_scoped.rs` hold the bound itself, over a
//! wider table than this file or the started-binary driving beside it
//! ([`crate::events_custom_bus_delivery_for_a_long_polling_consumer`], a husk now for the same
//! reason as this file) carried.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so a second
//! driving of a rule a sibling already pins in a stronger configuration is the first thing to go.
//! `automod` compiles every file beside it, so this one is still declared; it asserts nothing, on
//! purpose.
