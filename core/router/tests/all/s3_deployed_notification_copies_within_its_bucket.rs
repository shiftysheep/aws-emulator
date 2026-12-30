// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the driving it held MOVED, in full, into the crate that owns the deployment
//! it drove, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! It deployed one stack declaring an execution role, a copying `python3.12` function, the
//! `AWS::Lambda::Permission` that admits Amazon S3, two buckets carrying the same
//! `NotificationConfiguration` — one named by the template and one named by CloudFormation — and
//! a third bucket declaring none; then it wrote keys of several shapes and sizes and read the
//! copy the handler left beside each, and asserted the bucket with no configuration leaves none.
//! Every row of it now runs, unchanged, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/deployed_notification_copies_within_its_bucket.rs`,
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
