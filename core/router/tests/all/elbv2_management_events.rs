// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! It drove refused and served Elastic Load Balancing calls read back through
//! `cloudtrail:LookupEvents` over the assembled router: each call's own `eventName`, the serving
//! service's `eventSource`, `readOnly`, the FAULT SHAPE's name as a refused call's `errorCode`
//! where the caller saw the shape's `awsQueryError` code instead, no `responseElements` for a
//! refusal, and the id each caller's own response carried. Both halves are read without this
//! target, as this suite's own header already said of the first:
//!
//! * WHAT this service records of a call it serves or refuses — the kinds of call, both
//!   outcomes, four fault shapes over five operations and both halves of the request-id
//!   correlation — is
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone, drives the same `MultiServiceRouter` the
//!   production router uses, and reads the records out of the same shared log
//!   `cloudtrail:LookupEvents` reports;
//! * THAT a serving service's records are reported by `cloudtrail:LookupEvents` over the
//!   assembled router — a query-protocol service's fault-shape naming included — is pinned by
//!   the siblings of this family that stay, among them [`crate::iam_management_events`],
//!   [`crate::ec2_management_events`] and [`crate::sts_management_events`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its siblings already span is where that reach is bought most cheaply, which
//! is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose.
