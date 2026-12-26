// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of the AWS Batch resource types a
//! template may declare, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring a Batch estate (a compute environment, a job queue and a job
//! definition), created through AWS Batch's own calls and read back through that service's own
//! reads, with what the stack publishes for each resource resolving there — over the members
//! each declaration carries.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation
//! and AWS Batch on one engine itself rather than through `core/router/src/lib.rs`, and both
//! are crates the CloudFormation crate's own test target already links
//! (`service-com-amazonaws-batch-awsbatchv20160810` in that crate's manifest): its rows belong
//! in `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries — `cloudformation_provisions_mq_brokers.rs`
//! among them, moved there for this same reason — where they cost this binary nothing.
//!
//! The suites that NAME this one in their headers
//! (`cloudformation_provisions_batch_quota_shares.rs`,
//! `cloudformation_provisions_batch_consumable_resources.rs`) read nothing from it; they carry
//! their own rows and are unaffected.
