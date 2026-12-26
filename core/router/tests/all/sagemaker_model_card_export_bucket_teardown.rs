// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the service
//! that writes the document.
//!
//! What it drove: the teardown of a bucket a MODEL CARD EXPORT wrote into — the document held
//! under exactly the key `ExportArtifacts.S3ExportArtifacts` reported, nothing under a key no
//! answer named, `DeleteBucket` refused `BucketNotEmpty` while a document is still there and
//! answered 204 once the client's own deletes emptied it, over the rows of output path, export
//! count, card versions, the client's own objects and the two ways of emptying a bucket.
//!
//! It needed SageMaker and Amazon S3 and nothing else, and the SageMaker crate's own test binary
//! already mounts that pair on one engine (its training-run suites stage channel objects through
//! Amazon S3), so every row of it now runs at
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/model_card_export_bucket_teardown.rs`,
//! over the same two services on one shared engine and over the same rows.
//!
//! It is relocated rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A driving that needs only services the owning crate's own test binary mounts
//! is where that reach is bought most cheaply. Nothing here is imported by another suite.
