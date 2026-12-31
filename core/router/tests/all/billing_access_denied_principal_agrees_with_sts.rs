// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — that the principal Billing names in an `AccessDeniedException` is the
//! identity the token service reports for the SAME credential — needs Billing and the token
//! service crate Billing's own crate already depends on, and nothing else: it mounted those
//! two on a router of its own rather than the assembled one. It moved unchanged, assertion
//! for assertion, into
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/access_denied_principal_agrees_with_sts.rs`,
//! where both services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now. The one
//! reading it took from this crate's own helpers (the text of an XML element) travels with
//! it as a function of its own.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures — a binary that does not link blocks every release: a suite that
//! needs ONE service and a service that service's crate already depends on belongs in that
//! service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
