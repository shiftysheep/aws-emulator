// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links — the Bedrock control plane beside AWS IAM and AWS STS, all three of which that
//! crate links — so the decision it read is read there, over tables that span the same inputs:
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/model_invocation_logging_pass_role_boundary.rs`
//! (what the caller's own policies say about `iam:PassRole` for the delivery role, row by row),
//! `tests/all/model_invocation_logging_destination_validation.rs` (where the pass-role decision
//! sits among the destination's other pre-conditions) and `tests/all/model_invocation_logging.rs`
//! (the account the role ARN names, and the sentence a denial carries).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
