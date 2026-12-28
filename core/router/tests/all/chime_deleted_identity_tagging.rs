// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the tags of a Chime SDK Identity resource whose ARN names no live resource — one the
//! service deleted, one it never minted, and one deleted and created again under the same id —
//! across every member of the Amazon Chime family that can serve a tagging call naming it. It
//! mounted the five members that bind the family's shared tagging routes on one engine, so it
//! needed only those five of the service crates this crate's one integration-test target links,
//! whose compiled code has to stay inside the link budget.
//!
//! Those rules now run, unchanged and over the same five services on one engine, in the Chime
//! SDK Identity crate's own test target, which links those five crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/deleted_identity_tagging.rs`.
