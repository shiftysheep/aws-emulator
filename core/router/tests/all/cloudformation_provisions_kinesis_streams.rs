// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an `AWS::Kinesis::Stream`
//! declaration, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring a stream, created in Amazon Kinesis Data Streams and read
//! back through that service's own read, with the physical resource id and the outputs the
//! stack publishes resolving there — over the members a declaration carries and the Regions a
//! stack is deployed in.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation
//! and Amazon Kinesis on one engine itself rather than through `core/router/src/lib.rs`, and
//! both are crates the CloudFormation crate's own test target already links
//! (`service-com-amazonaws-kinesis-kinesis-20131202` in that crate's manifest): its rows belong
//! in `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries — `cloudformation_provisions_mq_brokers.rs`
//! among them, moved there for this same reason — where they cost this binary nothing.
//!
//! Nothing else in this directory reads anything from this file.
