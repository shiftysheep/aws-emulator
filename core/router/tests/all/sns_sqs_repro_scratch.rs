// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the Amazon SNS to Amazon SQS fan-out that never
//! belonged in this target, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a standard topic's repeated publishes of ONE body reaching the subscribed
//! queue, and a FIFO topic's publishes reaching a content-deduplicating FIFO queue under the
//! group and deduplication ids they were accepted with.
//!
//! Who holds those rules now:
//! `service-com-amazonaws-sns-amazonsimplenotificationservice`'s own
//! `tests/all/repeated_publish_delivery.rs`, which mounts Amazon SQS on the SAME engine as
//! Amazon SNS — as every suite of that crate's `tests/all/sqs_subscription_delivery.rs` harness
//! does — so the delivery is observed where a consumer observes it without this target growing.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures. A rule a service crate's own target can drive end to end is where that reach
//! is bought most cheaply. It asserts nothing, on purpose.
