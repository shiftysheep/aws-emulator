// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the driving it held MOVED, in full, into the crate that owns the deployment
//! it drove, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! It deployed, in each of three Regions, one stack declaring an execution role, a converting
//! `python3.12` function, the `AWS::Lambda::Permission` that admits Amazon S3, and a bucket whose
//! `NotificationConfiguration` names that function under a prefix-and-suffix key filter; then it
//! wrote a key the filter admits and one it excludes, and read the object the handler derived
//! back out of the bucket. Every row of it now runs, unchanged, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/notification_pipeline_in_the_stacks_region.rs`,
//! on that crate's own test router — which mounts CloudFormation, Amazon S3, AWS Lambda and IAM
//! on ONE engine, the four services this chain needs, exactly as the assembled router mounts
//! them.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A driving that needs only services the OWNING crate's own test router already mounts
//! is the cheapest reach to buy back, and it buys it without giving up a single row. The file is
//! left without items because this fixer's tool set can write a file but not remove one; the next
//! change to touch this directory should delete it.
