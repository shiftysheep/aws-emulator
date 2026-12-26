// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the control
//! plane that creates the feature group it drives.
//!
//! What it drove: a `CreateFeatureGroup` whose OFFLINE STORE cannot be created — refused HTTP
//! 400 `ValidationException` naming the Amazon S3 access-denied cause, with neither plane left
//! holding the group — beside the same create made with the write granted, which settles
//! `Created` and whose records are written and read.
//!
//! It needed the SageMaker control plane, the FeatureStore Runtime, Amazon S3 and IAM and
//! nothing else, and all four stand up in the SageMaker crate's own test binary (IAM is that
//! crate's dependency, Amazon S3 and the runtime its dev-dependencies), so every row of it now
//! runs at
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/failed_offline_store_feature_group.rs`,
//! over the same four services on one shared engine and over the same rows.
//!
//! It is relocated rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A driving that needs only services the owning crate's own test binary mounts
//! is where that reach is bought most cheaply. Nothing here is imported by another suite.
