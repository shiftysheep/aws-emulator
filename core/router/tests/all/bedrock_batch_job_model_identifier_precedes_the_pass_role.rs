// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links — the Bedrock control plane beside AWS IAM and AWS STS, all three of which that
//! crate links — so both halves of the order it read are read there:
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/unresolved_model_identifier.rs`
//! (the model identifier every job create resolves, and that it is resolved AHEAD of the
//! `iam:PassRole` step) and `tests/all/model_customization_pass_role.rs`
//! (`the_model_identifier_is_read_before_the_pass_role_decision`, which crosses the two for the
//! customization create), beside `tests/all/batch_job_pass_role_caller_boundary.rs` for the
//! caller-boundary half over every job create.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
