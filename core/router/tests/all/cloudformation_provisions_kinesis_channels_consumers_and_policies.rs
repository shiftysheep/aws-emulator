// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's driving of the Amazon Kinesis stream-consumer and
//! resource-policy types a template may declare, kept because `automod` declares one module per
//! `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring a stream consumer and a resource policy beside the stream
//! they belong to, registered through Amazon Kinesis's own calls and read back there, with what
//! the stack publishes for each resolving in that service.
//!
//! Where its rows belong: the CloudFormation crate's own test target already links Amazon
//! Kinesis, Amazon S3 and IAM (`service-com-amazonaws-kinesis-kinesis-20131202`,
//! `service-com-amazonaws-s3-amazons3` and
//! `service-com-amazonaws-iam-awsidentitymanagementv20100508` in its manifest), which is the
//! whole service set this suite mounted on one engine itself rather than through
//! `core/router/src/lib.rs` — so they belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries (`cloudformation_provisions_mq_brokers.rs`
//! among them, moved there for this same reason), where they cost this binary nothing.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land.
//!
//! Nothing else in this directory reads anything from this file.
