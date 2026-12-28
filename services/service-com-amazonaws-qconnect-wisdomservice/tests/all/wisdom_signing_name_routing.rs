// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a copy that LANDED under another name.
//!
//! The rows it held — which of the two views of the shared `wisdom` SigV4 signing name claims
//! each request, the claimant serving it in its own restJson1 envelope rather than a router
//! refusal, and the legacy alias model answering out of its OWN store under its own key — are
//! carried, row for row and assertion for assertion, by the sibling suite
//! `wisdom_endpoint_routing.rs` of this same test target, which mounts both views on one
//! engine exactly as `core/router/src/lib.rs` mounts them. Both files are the same relocation
//! of one router suite, made at the same time under two names, so only one of them may carry
//! the rows: a second copy would assert nothing new and would cost this binary the code twice.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
