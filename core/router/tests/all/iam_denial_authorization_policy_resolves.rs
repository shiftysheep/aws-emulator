// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the policy
//! documents it reads.
//!
//! What it held — a policy URI that `GetRequestAuthorizationDetails` publishes for an
//! authorization id reading back, through `GetRequestAuthorizationPolicy` for that same id,
//! the document of that policy as it was captured with the denied request, and a URI no
//! policy of the record carries resolving to nothing — needs IAM and IAM Toolbox and
//! nothing else. IAM Toolbox is already in the IAM crate's own dependency closure, so both
//! services mount on ONE engine inside that crate's own test target exactly as
//! `core/router/src/lib.rs` mounts them. It moved there unchanged, assertion for assertion
//! and row for row, as
//! `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/\
//! denial_authorization_policy_resolves.rs`, reading the awsQuery helpers that crate's own
//! `user_lifecycle.rs` publishes rather than this directory's `query_wire` — so nothing it
//! asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and its compiled
//! code has to stay inside the size ceiling the x86-64 release links under — a binary that
//! does not link blocks every release. A suite the services of one crate's own closure can
//! state end to end is where that reach is bought most cheaply.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change able to delete a path should delete it.
