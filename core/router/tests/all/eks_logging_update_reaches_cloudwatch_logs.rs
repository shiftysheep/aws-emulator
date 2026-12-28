// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the logging-update workflow, whose rule the
//! two siblings beside it pin over wider tables.
//!
//! What it held: `UpdateClusterConfig` carrying a `logging` configuration, the update id it
//! answers with polled through `DescribeUpdate` until it reports `Successful`, and only then the
//! group `/aws/eks/<cluster name>/cluster` and one record-carrying stream per enabled type read
//! out of CloudWatch Logs — over a table of how many types one call enables and of the same call
//! made twice, on an emulator mounting Amazon EKS and CloudWatch Logs alone, over fabricated
//! subnet ids and with request authentication off.
//!
//! Where that rule is asserted now:
//! [`crate::eks_disabled_logging_then_enabled_reaches_cloudwatch_logs`] walks the same
//! `UpdateClusterConfig`-to-`Successful` workflow and reads the same group out of CloudWatch
//! Logs, over the same generalisation (one type, two types, every declared type, and a control
//! row that enables nothing), but on the WHOLE assembled router with every request SIGNED and
//! verified, against a cluster whose VPC, subnets and role all resolve, and with the
//! who-owes-the-export rows a retried call under one `clientRequestToken` is answered with;
//! [`crate::eks_control_plane_logging_changed_again`] pins what a SEQUENCE of such changes
//! leaves in the group, which is the one axis neither of the others reaches. The streams named
//! after each control plane component stay pinned by [`crate::eks_control_plane_logs`], which
//! owns the one copy of the EKS-and-CloudWatch-Logs harness this file used to drive.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule a sibling already pins over a wider
//! table, under weaker conditions, is where that reach is bought most cheaply. The file stays
//! because `automod` declares one module per `.rs` file beside it and the tooling that emptied
//! this one cannot remove a file; the next change to touch this directory should delete it.
