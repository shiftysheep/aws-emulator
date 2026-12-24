// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate carries.
//!
//! What it held — that the MIME content `PutRawMessageContent` installs is the bytes Amazon S3
//! holds for the object the request's `s3Reference` names, and that the documented
//! `InvalidContentLocation` reasons are properties of the real bucket (its Region, its owning
//! account, and a policy that does not grant WorkMail the read) — needs WorkMail Message Flow
//! and Amazon S3 and nothing else, and the WorkMail Message Flow crate DEPENDS on the service
//! that owns objects, so it stages every object through S3's own `CreateBucket`/`PutObject`/
//! `PutBucketPolicy` seams on one shared engine in its own test binary.
//!
//! Its rows are read there, over the same axes and more:
//! `services/service-com-amazonaws-workmailmessageflow-giraffemessageintransitservice/tests/\
//! all/s3_object_resolution.rs` (the bytes, the key, the bucket, the version a reference names,
//! and what S3 did to the object between two updates), `bucket_policy_content_location.rs` (the
//! grant the bucket policy makes or withholds) and `raw_message_content.rs` (the bucket's Region
//! and owning account). Nothing it asserted is unasserted now.
//!
//! It is empty rather than kept because this crate's ONE integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
