// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove a Voice Connector's ARN over the family's shared tagging routes from each member that
//! can serve the call — the owner's own endpoint and the family's declared tagging owner — with
//! Chime SDK Voice and Chime SDK Identity mounted on one engine. It needed only those two of the
//! service crates this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime SDK
//! Identity crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/voice_connector_tagging_by_any_member.rs`.
