// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a fan-out its
//! siblings already pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: the management-event fan-out observed from a client whose long poll was already
//! in flight when the call was made, and the depth a rule pinned to another call's name reports,
//! driven against the built binary over TLS with signed calls.
//!
//! Who holds that fan-out now: [`crate::cloudtrail_dynamodb_api_call_events`], which spans the
//! envelope fields a pattern may pin in process, and
//! [`crate::cloudtrail_api_call_events_route_by_name_and_region`], which pins the routing by
//! call name and Region on the started binary this target already pays for.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a
//! fan-out a sibling already spans over a wider table is where that reach is bought most
//! cheaply. It asserts nothing, on purpose.
