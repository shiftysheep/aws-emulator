// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the data plane `GetDataEndpoint` discovers being an authority this
//! emulator answers on, with that plane's media reads bound there and the control-plane
//! address answering the half that is not — needs the Kinesis Video Streams control plane
//! and the family's two media planes and nothing else: it mounted those three on a router
//! of its own rather than the assembled one. It moved unchanged, assertion for assertion,
//! into
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/discovered_data_plane.rs`,
//! where the same three are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them, beside the control plane's own
//! `tests/all/stream_data_endpoint.rs` that pins the socket half — so nothing it asserted
//! is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures: a suite that needs
//! ONE service family's planes belongs in that family's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
