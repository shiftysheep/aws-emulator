// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the control
//! plane whose delete it drives, as
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/feature_store_group_deletion.rs`,
//! with every row and every assertion it carried, and with the two spans it slept through
//! POLLED for instead. That test target links the SageMaker control plane and the
//! FeatureStore Runtime whose OnlineStore the delete withdraws, so both halves still run on
//! ONE engine and are driven over the wire.
//!
//! Why it is empty rather than gone: `automod` declares one module per `.rs` file in this
//! directory, so a fix may empty a file but not remove one. It is empty because this
//! crate's one integration-test target links EVERY service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release.
