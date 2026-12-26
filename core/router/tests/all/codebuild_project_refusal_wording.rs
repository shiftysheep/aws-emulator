// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It carried the same rule as `codebuild_service_role_trust.rs` beside it — that a request
//! handing CodeBuild a service role it cannot assume is refused with HTTP 400
//! `InvalidInputException` stating AWS's own three numbered conditions, the same fixed sentence
//! whatever made the role unassumable and wherever a role is resolved, with nothing left behind.
//! The two are now ONE table-driven test in the CodeBuild crate's own
//! `tests/all/service_role_trust.rs`, which crosses every reason a role cannot be assumed with
//! both operations that resolve one and asserts the collected sentences are a single member.
//!
//! It moved because it needs only the two services that crate's own suites already mount on one
//! engine (CodeBuild and IAM), and because this crate's one integration-test target links every
//! service crate: its compiled code has to stay inside the link budget. The file is left without
//! items for that same reason, as `zz_diag_codebuild_hang.rs` is.
