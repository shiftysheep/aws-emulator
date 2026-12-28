// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a Chime SDK meeting's tagging identity — the meeting in the Chime SDK
//! Meetings store and its tags in the family's shared directory — is published as ONE fact by
//! every call that changes it, observed from the sibling that serves the family's `/tags` routes.
//! It needed only those two of the service crates this crate's one integration-test target links,
//! whose compiled code has to stay inside the link budget.
//!
//! Those rules now run, unchanged and over the same two services on one engine, in the Chime SDK
//! Identity crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/meeting_tagging_identity_is_published_atomically.rs`.
