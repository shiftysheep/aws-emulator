// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an `AWS::KMS::Key` declaration,
//! kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring a key, created in AWS KMS, with the identifiers the stack
//! publishes for it resolving there and a queue keyed by one of them reaching the same key —
//! over the properties a declaration carries, the intrinsics an output reads it with and the
//! identifier forms KMS is asked about it by.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation,
//! AWS KMS and Amazon SQS on one engine itself rather than through `core/router/src/lib.rs`,
//! and all three are crates the CloudFormation crate's own test target already links
//! (`service-com-amazonaws-kms-trentservice` and `service-com-amazonaws-sqs-amazonsqs` in that
//! crate's manifest): its rows belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries — `cloudformation_provisions_mq_brokers.rs`
//! among them, moved there for this same reason — where they cost this binary nothing.
//!
//! Nothing else in this directory reads anything from this file.
