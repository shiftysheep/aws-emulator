// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a metric-stream estate lifecycle its sibling drives in full,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: a stack whose template declares a metric-stream estate reaching a terminal
//! status from the clock alone, each declared resource created through the service that owns it,
//! each stream then read back with the one filter half its declaration carried and the delivery
//! stream it names, and every resource removed from its owning service when the stack is
//! deleted.
//!
//! Who holds that lifecycle now: [`crate::cloudformation_monitoring_metric_streams_lifecycle`],
//! which drives the SAME estate over the same five services on one engine and strictly more of
//! it — a CREATE change set waited for and executed (the shape `aws cloudformation deploy`
//! takes) rather than a plain `CreateStack`, two streams rather than one, the listing walked to
//! find the one that EXCLUDES a namespace, the stop of each stream, the destination emptied, the
//! destroy, and the reads that show what is left. Each phase of it waits for its CONDITION in a
//! poll loop, so nothing this file asserted about the estate settling is unasserted now.
//!
//! What is knowingly given up: the two rows that were this file's own — the `ValidationError`
//! CloudFormation answers for a stack name nothing resolves to, which the CloudFormation suites
//! of this directory answer for their own stacks, and the destination bucket's policy, which the
//! Firehose-to-Amazon S3 suites beside them carry.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every router suite, and the x86-64 release refuses
//! to link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release. Two drivings of one estate's lifecycle is where that
//! reach is bought most cheaply. It asserts nothing, on purpose; the next change that can delete
//! a path should delete it.
