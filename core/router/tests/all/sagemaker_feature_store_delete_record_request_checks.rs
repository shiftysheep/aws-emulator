// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the control
//! plane that DEFINES the feature group it drives.
//!
//! What it drove: the checks a Feature Store `DeleteRecord` makes on the REQUEST — an
//! `EventTime` that states no instant refused, one that does served, and a `HardDelete` before
//! the stored record's instant refused — in every combination of `TargetStores` and of the
//! stores the group has, with only the WRITE following the stores.
//!
//! It needed the SageMaker control plane and the SageMaker FeatureStore Runtime and nothing
//! else, and that runtime is the SageMaker crate's own dev-dependency, mounted beside it on one
//! engine by its `feature_store_*` suites, so every row of it now runs at
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/feature_store_delete_record_request_checks.rs`,
//! over the same two services on one shared engine and over the same rows.
//!
//! It is relocated rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A driving that needs only services the owning crate's own test binary mounts
//! is where that reach is bought most cheaply. Nothing here is imported by another suite.
