// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests, at
//! `services/service-com-amazonaws-s3-amazons3/tests/all/create_bucket_identity_policy_decision.rs`.
//!
//! It drove three services — IAM holding the role and its documents, STS minting the session
//! credential, and Amazon S3 deciding the bucket create against them — and all three are
//! mounted by the S3 crate's OWN test target, which takes IAM and STS as dev-dependencies the
//! way its sibling identity suites do. So nothing it read needed the fully assembled router,
//! and every row of it runs unchanged beside the other suites of the service that decides the
//! call.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace and every suite here, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite whose services its owning crate already mounts costs that budget
//! nothing once it lives there.
//!
//! The file is left without items because `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare.
