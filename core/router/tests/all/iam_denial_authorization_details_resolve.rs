// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the authorization id an IAM `AccessDenied` points at naming the record IAM
//! Toolbox's `GetRequestAuthorizationDetails` serves for that one refused request, and an id
//! nothing was refused under naming no record — needs IAM and IAM Toolbox and nothing else. It
//! moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/denial_authorization_details.rs`,
//! where the two are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (IAM Toolbox is already a dependency of that crate) —
//! so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures: a binary that does not link blocks every release, and a suite that
//! needs no third service belongs in the crate that owns the rule.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change that can delete a path should delete it.
