// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the OWNING crate carries.
//!
//! What it held — Kinesis `CreateChannel` resolving the service execution role the channel
//! would deliver as before the EXISTENCE of the source streams its request names, so a create
//! naming a role this account's IAM answers about as unassumable is refused with the modelled
//! `ValidationException` whatever streams it names, and only a create whose role holds is then
//! refused for a stream this account and Region hold nothing for
//! — needs Kinesis and IAM and nothing else, which is a pair the OWNING crate's own test
//! binary mounts on one engine.
//!
//! It lives there, row for row, in
//! `services/service-com-amazonaws-kinesis-kinesis-20131202/tests/all/channel_service_execution_role.rs`,
//! beside the rest of the rule about that role — one suite, because it is ONE ordering rule
//! and not two rules about two resources.
//!
//! It belongs there rather than here because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures. A suite that needs one service
//! crate and one other belongs in that service's test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
