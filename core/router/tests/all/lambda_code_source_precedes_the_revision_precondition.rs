// SPDX-License-Identifier: CC0-1.0

//! Empty on purpose, and declared because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! The suite this file held — the order `UpdateFunctionCode` decides its `RevisionId` precondition
//! in, against a deployment package the object store will not hand over — now lives in the owning
//! service's own crate, at
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/code_source_precedes_the_revision_precondition.rs`,
//! where Amazon S3 is mounted beside Lambda on one engine: both services are reached there, and
//! this target's binary is at the size the release can still link.
