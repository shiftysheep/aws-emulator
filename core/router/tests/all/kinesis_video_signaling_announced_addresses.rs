// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — every address the Kinesis Video signaling surface hands a client to DIAL
//! (the control plane's `GetSignalingChannelEndpoint` `HTTPS`/`WEBRTC` and `WSS`
//! `ResourceEndpoint`s, and the `Uris` of every TURN credential set `GetIceServerConfig`
//! issues at the endpoint that answer named) being an authority this process ANSWERS on,
//! over the addressings a client can carry — needs the Kinesis Video Streams control plane
//! and the signaling data plane and nothing else: it mounted those two on a router of its own
//! rather than the assembled one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/tests/all/announced_addresses.rs`,
//! where the same two are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures: a suite that needs ONE service
//! family's planes belongs in that family's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
