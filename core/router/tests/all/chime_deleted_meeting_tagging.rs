// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the tags of a Chime SDK meeting ARN that names no live meeting — one a delete removed
//! and one nothing ever minted — across the two services that can serve a tagging call for it,
//! Chime SDK Meetings and the family's declared tagging owner. It needed only those two of the
//! service crates this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! Those rules now run, unchanged and over the same two services on one engine, in the Chime SDK
//! Identity crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/deleted_meeting_tagging.rs`.
