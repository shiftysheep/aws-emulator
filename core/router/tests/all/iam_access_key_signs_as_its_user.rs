// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the access key `iam:CreateAccessKey` mints for a user speaking for THAT
//! user, in every service that resolves a caller from the presented access key id, and a key
//! the account holds no record of resolving to the ambient identity — needs IAM and STS and
//! nothing else. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/access_key_speaks_for_its_user.rs`,
//! where the two are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (STS is a `[dev-dependencies]` entry of that crate) —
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
