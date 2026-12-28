// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate that owns the
//! planes it drove.
//!
//! What it held — that `PutBucketNotificationConfiguration` naming a FIFO QUEUE as a destination
//! is refused for that restriction by name while a destination reference failing the ARN pattern
//! its member publishes is refused by quoting that pattern, and that the `s3:TestEvent` a
//! validated queue destination receives states its `Time` to the millisecond — needs Amazon S3
//! and the destination's own service, Amazon SQS, and nothing else. Amazon SQS is already a
//! dev-dependency of the Amazon S3 crate, so the suite moved unchanged, assertion for assertion,
//! into
//! `services/service-com-amazonaws-s3-amazons3/tests/all/notification_destination_refusal_wording.rs`,
//! where both are mounted on one shared engine exactly as `core/router/src/lib.rs` mounts them —
//! so nothing it asserted is unasserted now. The rows that needed S3 ALONE had already moved
//! into that crate's own suites, which this file's earlier header named.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
