// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links — the Bedrock control plane beside AWS IAM and AWS STS, all three of which that
//! crate links — so the decision it read is read there, over tables that span the same inputs:
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/model_customization_pass_role.rs`
//! (the whole `iam:PassRole` decision `CreateModelCustomizationJob` is settled by, the role
//! forms it admits, the denial's sentence and the mint read back),
//! `tests/all/batch_job_pass_role_caller_boundary.rs` (the DOCUMENT in force on the caller,
//! over every job create) and `tests/all/job_pass_role_source_arn.rs` (the condition context the
//! decision is taken under).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
