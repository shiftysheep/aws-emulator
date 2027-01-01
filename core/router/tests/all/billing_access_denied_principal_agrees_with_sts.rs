// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate
//! that owns the operations it drove.
//!
//! What it held — that the principal Billing names in an `AccessDeniedException`
//! is the identity `sts:GetCallerIdentity` answers for the SAME credential, over
//! every Billing operation that identifies a view by ARN and every form of a
//! foreign ARN — needs Billing and the token service and nothing else, and the
//! Billing crate DEPENDS on that crate (it resolves the caller identity out of
//! its store on every such refusal), so it mounts both on one engine exactly as
//! `core/router/src/lib.rs` does. It moved unchanged, assertion for assertion, to
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/access_denied_principal_agrees_with_sts.rs`,
//! so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to
//! link a binary whose code reaches further than the limit the merge gate
//! measures: a suite that needs no service this target alone assembles belongs
//! beside the service it drives.
//!
//! `automod` declares it as an empty module, which runs no test; the next change
//! able to delete a file here should delete it.
