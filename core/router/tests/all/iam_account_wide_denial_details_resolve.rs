// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the refusal it
//! reads.
//!
//! What it held — a refusal decided on the ACCOUNT-WIDE resource carrying the pointer at its
//! own authorization details, over the whole family of operations decided on `*` and both
//! decisions that reach a refusal, with the id resolving to a record of that one request —
//! needs IAM and IAM Toolbox and nothing else. IAM Toolbox is already in the IAM crate's own
//! dependency closure, so both services mount on ONE engine inside that crate's own test
//! target exactly as `core/router/src/lib.rs` mounts them. It moved there unchanged,
//! assertion for assertion and row for row, as
//! `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/\
//! account_wide_denial_details_resolve.rs`, reading the awsQuery helpers that crate's own
//! `user_lifecycle.rs` publishes rather than this directory's `query_wire` — so nothing it
//! asserted is unasserted now, and it sits beside the entity-and-collection half of the same
//! rule, which moved into that crate earlier as `denial_authorization_details.rs`.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and its compiled code has
//! to stay inside the size ceiling the x86-64 release links under — a binary that does not
//! link blocks every release.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change able to delete a path should delete it.
