// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate that owns the
//! check it drove.
//!
//! What it held — that `StartExperiment` checks the template's `roleArn` is trusted by
//! `fis.amazonaws.com` before it creates anything, refusing the start with
//! `ValidationException` (HTTP 400) and creating no experiment when the trust policy
//! withholds the grant, and going ahead when the account's IAM store holds no role for that
//! ARN at all — needs AWS Fault Injection Service and the IAM records it resolves the role
//! against, and nothing else. The IAM crate is a dependency of the FIS crate already, and
//! that crate's own `tests/all/execution_role_is_one_lookup.rs` mounts the two services on
//! one shared engine exactly as `core/router/src/lib.rs` mounts them, so the suite moved
//! unchanged, row for row and assertion for assertion, into
//! `services/service-com-amazonaws-fis-faultinjectionsimulator/tests/all/execution_role_trust.rs`
//! — the one helper it borrowed from a sibling suite here (the
//! `application/x-www-form-urlencoded` component encoder) is the `percent-encoding` codec
//! that crate's `untag_resource.rs` already uses. Nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary. The
//! PERMISSION half of the same gate stays here (`fis_execution_role_permissions.rs`), which
//! that crate's `action_privileges_gate.rs` names as living in this directory.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
