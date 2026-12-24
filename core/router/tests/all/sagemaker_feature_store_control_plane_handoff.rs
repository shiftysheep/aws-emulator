// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the control
//! plane the hand-off starts at, as
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/feature_store_control_plane_handoff.rs`,
//! with every row and every assertion it carried. That test target links the SageMaker
//! control plane and the FeatureStore Runtime that serves its groups' records — the two
//! crates this hand-off needs — rather than every service crate of the workspace, so the
//! same two services are still mounted on ONE engine and driven over the wire.
//!
//! The counterpart suites moved with it: `feature_store_group_deletion`,
//! `feature_store_default_ttl` and `feature_store_update_record_feature_count`, which share
//! its harness.
//!
//! Why it is empty rather than gone: `automod` declares one module per `.rs` file in this
//! directory, so a fix may empty a file but not remove one. It is empty because this
//! crate's one integration-test target links EVERY service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A suite whose
//! services are all linked by one crate's own test target is where that reach is bought
//! back without losing coverage.
