// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It re-drove, against the BUILT BINARY started on a port of its own, the rule
//! [`crate::autoscaling_refresh_checkpoint_event_reaches_its_queue_target`] states and drives
//! over a router assembled in-process: every threshold a rolling instance refresh REACHES is
//! announced on the account's default EventBridge bus under `source` `aws.autoscaling` and the
//! checkpoint `detail-type`, and a rule whose pattern matches delivers it to that rule's Amazon
//! SQS target. That suite owns the rule and the table of refreshes behind it; what stood here
//! was a second driving of it through the heaviest harness in this directory, and nothing reads
//! this module.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply, which is why every other `zz…` file
//! beside it is a husk too. It asserts nothing, on purpose.
