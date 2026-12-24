// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate's own suites already pin, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a CloudWatch Logs subscription filter with a Kinesis data stream destination,
//! driven against the built binary over TLS with signed calls — the stream reaching the status
//! it takes records in, the put being served, and the delivery arriving at the destination.
//!
//! Who holds that rule now: the CloudWatch Logs crate's own suites
//! `subscription_filter_log_class_delivery`, `subscription_delivery_signed_requests` and
//! `subscription_destination_health_check`, which span row for row which records the
//! destination holds, what each frame carries, the group classes that refuse the put and the
//! credentials the delivery is made under — the whole table this suite drove one scenario of.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
