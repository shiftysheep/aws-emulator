// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so every rule it read is read there.
//!
//! What it held: that a schedule's series OPENS at the instant it starts — its `StartDate`,
//! or the instant the schedule was written when it states none — with a `rate(value unit)`
//! expression's first occurrence AT that opening instant and its interval the gap between
//! consecutive occurrences, a `cron(fields)` expression naming its own instants which the
//! opening instant only bounds, and the occurrence after the first reaching the target too;
//! judged on the `<aws.scheduler.scheduled-time>` each delivery carried, on a queue
//! subscribed to the Amazon SNS topic the schedule targeted.
//!
//! Its own header gave the reason it lived here — three services having to agree — which no
//! longer holds: the scheduler crate's own harness
//! (`services/service-com-amazonaws-scheduler-awschronosservice/tests/all/sns_target_harness.rs`)
//! mounts Amazon SNS, Amazon SQS and IAM beside EventBridge Scheduler on ONE engine. Where
//! each half is read now, in that crate:
//!
//! * `tests/all/occurrence_timing.rs` — an occurrence invoked AT the instant the expression
//!   names, bounded below by `StartDate` and never before it, and consecutive occurrences of
//!   a recurring expression spaced BY THE SERVER at the cadence the expression states;
//! * `tests/all/schedule_invocation.rs` — the same table over the forms of the expression and
//!   over a series opening at a `StartDate` stated ahead of the write;
//! * `tests/all/server_paced_dispatch.rs` — the cadence being the server's rather than the
//!   consumer's polling;
//! * `src/state/occurrence.rs` and `src/state/invocation.rs` — the instants every form of
//!   expression names, and where a series opens, over the whole class, with no wait at all;
//! * `tests/all/default_event_payload.rs` and `tests/all/target_resource_policy_denial.rs` —
//!   the Amazon SNS leg, each reading the `Notification` envelopes a subscribed queue holds.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of a rule the crate suites above already span is
//! where that reach is bought most cheaply. It asserts nothing, on purpose.
