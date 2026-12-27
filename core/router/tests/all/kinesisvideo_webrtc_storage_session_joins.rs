// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — a WebRTC storage session belonging to the signaling channel the CONTROL
//! plane holds: either participant opening the session, the viewer quota and the refusal past
//! it, a `channelArn` naming no channel on both joins, the IAM gate on each join, a refused
//! body, and the delete interlock and media-storage refusal classes around the mapping —
//! needs the WebRTC storage plane, the Kinesis Video Streams control plane, the signaling
//! registry both read and the two services holding the identity a join is authorized against,
//! and nothing else: it mounted those five on a router of its own rather than the assembled
//! one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-kinesisvideowebrtcstorage-awsacuityroutingservicelambda/tests/all/storage_session_joins.rs`,
//! where the same five are mounted on one router over one shared engine exactly as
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
