// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an `AWS::CloudWatch::MetricStream`
//! declaration, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring a metric stream, created through CloudWatch's own
//! `PutMetricStream` and read back through `GetMetricStream`, updated and deleted with the
//! stack — over the members a declaration carries, the namespace filter it names, and the
//! intrinsics its outputs are written with.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation,
//! CloudWatch, Amazon Data Firehose, Amazon S3 and IAM on one engine itself rather than through
//! `core/router/src/lib.rs`, and every one of them is a crate the CloudFormation crate's own
//! test target already links: its rows belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries — `cloudformation_provisions_mq_brokers.rs`
//! among them, moved there for this same reason — where they cost this binary nothing.
//!
//! Nothing else in this directory reads anything from this file.
