// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the driving it held MOVED, in full, into the crate that owns the deployment
//! it drove, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! It deployed, in each of three Regions, one stack declaring an `AWS::SQS::Queue`, the
//! `AWS::SQS::QueuePolicy` that grants Amazon S3 the publish on it, and an `AWS::S3::Bucket`
//! whose `NotificationConfiguration` names that queue; then it wrote an object into the bucket
//! the stack created and read the record the queue the stack created was handed. Every row of it
//! now runs, unchanged, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/queue_notification_estate_in_the_stacks_region.rs`,
//! which mounts CloudFormation, Amazon S3 and Amazon SQS on ONE engine — the three services this
//! estate needs, all of them already dependencies of that crate — exactly as
//! `core/router/src/lib.rs` mounts them.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A driving that needs only services the OWNING crate can mount itself is the cheapest
//! reach to buy back, and it buys it without giving up a single row. The file is left without
//! items because this fixer's tool set can write a file but not remove one; the next change to
//! touch this directory should delete it.
