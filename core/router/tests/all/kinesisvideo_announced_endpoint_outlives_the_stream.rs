// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — a discovered data endpoint outliving the stream it was announced for, so
//! a read made there once the stream is gone is answered with the serving operation's own
//! modelled missing-resource refusal rather than failing at the socket — needs the Kinesis
//! Video Streams control plane and the family's media planes and nothing else: it mounted
//! those on a router of its own rather than the assembled one. It moved unchanged, assertion
//! for assertion, into
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/announced_endpoint_outlives_the_stream.rs`,
//! where the same services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures: a suite that needs
//! ONE service family's planes belongs in that family's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
