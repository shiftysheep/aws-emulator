// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! The rule it carried — that a build project RUNS AS the role the request hands CodeBuild, so a
//! role this account's IAM does not hold, or one whose trust policy does not let
//! `codebuild.amazonaws.com` assume it, is refused with `InvalidInputException` (HTTP 400)
//! carrying AWS's own three numbered conditions, with nothing created or started — now lives in
//! the CodeBuild crate's own `tests/all/service_role_trust.rs`.
//!
//! It moved because it needs only the two services that crate's own suites already mount on one
//! engine (CodeBuild and IAM), and because this crate's one integration-test target links every
//! service crate: its compiled code has to stay inside the link budget, so a suite that does not
//! need the assembled router belongs in the crate that owns the rule. The file is left without
//! items for that same reason, as `zz_diag_codebuild_hang.rs` is.
