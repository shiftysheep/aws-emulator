// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a SECOND READING of the `AWS/SQS` series a sibling already
//! pins over a wider table, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the counters a DRIVEN queue totals — one observation per message a send
//! added, per message a poll handed over, per poll that handed over none and per message a
//! consumer deleted, each in the unit the series publishes — read through CloudWatch's
//! `GetMetricData` rather than through `GetMetricStatistics`.
//!
//! Who holds that rule now:
//!
//! * [`crate::sqs_queue_metric_series`], the suite whose harness this one borrowed, states
//!   and spans the `AWS/SQS` series itself — which observation each data-plane call
//!   publishes, the dimension it carries, the unit it is published in, and the explicit zero
//!   a period carrying no event reports — over a wider table than this file's rows;
//! * the CloudWatch crate's own suites state what `GetMetricData` answers for a series
//!   (`published_data_is_queryable`, `due_datapoints_on_a_read`, `unit_read_identity`,
//!   `metric_data_slot_budget` among them), so the OTHER reader is pinned where that
//!   operation lives.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second reading
//! of a rule a sibling already pins over a wider table is where that reach is bought most
//! cheaply. It asserts nothing, on purpose.
