// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — this file is intentionally empty and carries no test; `automod` declares it as
//! a module of this target with nothing in it.
//!
//! The execution-role TRUST rule it was written to hold — that `StartExperiment` checks the
//! template's `roleArn` is trusted by `fis.amazonaws.com` before it creates anything, refusing
//! the start with `ValidationException` (HTTP 400) and creating no experiment when the trust
//! policy withholds the grant, and going ahead when the account's IAM store holds no role for
//! that ARN at all — is held by the sibling suite `execution_role_trust.rs`, which landed on
//! mainline with the same move out of `core/router/tests/all/fis_execution_role_trust.rs` while
//! this branch was open. Two copies of one rule is a copy too many, so this one carries no
//! assertions; nothing it asserted is unasserted.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change able to delete a file should delete it.
