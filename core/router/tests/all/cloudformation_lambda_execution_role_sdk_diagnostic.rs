// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! The rule it read — that a CloudFormation resource provider reports a refusal of the owning
//! service as the EXCEPTION that service's own SDK raises, the whole of it quoted inside the
//! `RequestToken`/`HandlerErrorCode` envelope — is pinned in the CloudFormation crate's own
//! target instead, by
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/lambda_execution_role_sdk_diagnostic.rs`,
//! over the same rows: each shape of trust policy AWS Lambda cannot be handed, the same rule on
//! an UPDATE, and the control refusal that service answered over the wire at another status and
//! in another class.
//!
//! AWS Lambda and IAM are mounted beside CloudFormation by that crate's own harness, on the one
//! engine its suites share, so nothing of what this file drove needs the assembled router. It
//! moved because this crate's `tests/all` binary links every service crate and every router
//! suite and is at the limit the x86-64 release can link: a suite the CloudFormation crate's own
//! target can carry adds nothing to it.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
