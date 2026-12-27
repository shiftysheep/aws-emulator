// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! It drove Amazon RDS control-plane calls read back through `cloudtrail:LookupEvents` over the
//! assembled router: the call's own `eventName`, the serving service's `eventSource`, the
//! parameters the request carried with every member the model declares `@sensitive` replaced by
//! CloudTrail's fixed redaction literal, and, for a failed call, the FAULT SHAPE's name as
//! `errorCode` rather than the `awsQueryError` code the caller saw. Both halves are read without
//! this target:
//!
//! * WHAT this service records of a call it serves or refuses — the kinds of call, both
//!   outcomes, every sensitive member of its model and both relations a wire code can have to
//!   its shape name — is
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone, drives the same `MultiServiceRouter` the
//!   production router uses, and reads the records out of the same shared log
//!   `cloudtrail:LookupEvents` reports;
//! * THAT a serving service's records are reported by `cloudtrail:LookupEvents` over the
//!   assembled router — a query-protocol service's fault-shape naming included — is pinned by
//!   the siblings of this family that stay, among them [`crate::iam_management_events`],
//!   [`crate::ec2_management_events`] and [`crate::sts_management_events`], which drive that
//!   same query protocol, and by the `awsJson1_1` and `restJson1` ones beside them.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its siblings already span is where that reach is bought most cheaply, which
//! is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose.
