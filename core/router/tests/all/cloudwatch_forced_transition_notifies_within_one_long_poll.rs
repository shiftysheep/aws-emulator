// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It read the PROMPTNESS of a forced transition's SNS delivery and the ENVELOPE that delivery is
//! wrapped in — one long-polling receive per transition, over the three services the chain needs:
//! CloudWatch publishes, SNS fans out, SQS holds what arrived. The CloudWatch crate's own test
//! target mounts exactly those three on one engine, so the suite now lives there, with its rows
//! and its assertions intact, as
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/forced_transition_notifies_within_one_long_poll.rs`.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare.
//!
//! Why it moved at all: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that drives only
//! services another crate's target already mounts buys that reach for nothing.
