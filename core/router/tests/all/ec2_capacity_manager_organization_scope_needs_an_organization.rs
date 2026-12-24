// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — EC2 Capacity Manager's organization-wide scope being refused for an account
//! that belongs to no organization and served once AWS Organizations holds one, with the scope
//! each update records read back afterwards — needs Amazon EC2 and that control plane and
//! nothing else: it mounted those two on a router of its own rather than the assembled one. It
//! moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/capacity_manager_organization_scope.rs`,
//! where both are mounted on one shared engine exactly as `core/router/src/lib.rs` mounts them
//! (that crate already takes AWS Organizations as a test-only dependency, for the image
//! organization path suite that mounts it for the same reason) — so nothing it asserted is
//! unasserted now. The refusal's wording is read there through that crate's own envelope
//! readers (`error_code`, `error_message`) rather than through this crate's escaper.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release: a suite that needs
//! TWO services belongs in the test binary of the crate that owns the operation under test.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
