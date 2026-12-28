// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It compared the refusal a tagging call earns for an ARN whose owner holds no resource under
//! it — one the owner deleted, and one it never minted — between that owner and every other
//! member of the Amazon Chime family that can serve the call. It mounted the five members that
//! bind the family's shared tagging routes on one engine, so it needed only those five of the
//! service crates this crate's one integration-test target links, whose compiled code has to
//! stay inside the link budget.
//!
//! Those rules now run, unchanged and over the same five services on one engine, in the Chime
//! SDK Identity crate's own test target, which links those five crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/withdrawn_arn_refusal_round_trips.rs`.
