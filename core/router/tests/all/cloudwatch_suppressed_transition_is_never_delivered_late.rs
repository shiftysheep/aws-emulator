// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It read the LATE half of the `ActionsEnabled` rule — a transition made while an alarm's
//! actions are off is never delivered, not then and not once the switch comes back on, however
//! long the alarm is left suppressed and however often its own evaluation re-grades it — over the
//! three services that chain needs: CloudWatch publishes, SNS fans out, SQS holds what arrived.
//! The CloudWatch crate's own test target mounts exactly those three on one engine, so the suite
//! now lives there, with its rows and its assertions intact, as
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/suppressed_transition_is_never_delivered_late.rs`.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare.
//!
//! Why it moved at all: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that drives only
//! services another crate's target already mounts buys that reach for nothing.
