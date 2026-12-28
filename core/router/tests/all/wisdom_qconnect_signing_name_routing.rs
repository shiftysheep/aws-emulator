// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — which of the two models of the `wisdom` endpoint claims each request, and
//! the claimant serving it out of its own store in its own restJson1 envelope — needs the
//! Amazon Q in Connect model and the legacy Amazon Connect Wisdom model of that SAME
//! endpoint and nothing else: it mounted those two on a router of its own rather than the
//! assembled one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-qconnect-wisdomservice/tests/all/wisdom_endpoint_routing.rs`,
//! where both are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs ONE endpoint's two views belongs in that endpoint's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
