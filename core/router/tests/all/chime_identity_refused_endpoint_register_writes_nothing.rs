// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a register refused because its `ResourceArn`'s Amazon Pinpoint
//! application does not resolve materialises nothing — no endpoint, no spent
//! `ClientRequestToken` and no spent endpoint slot — and so needed two of the service crates
//! this crate's one integration-test target links, whose compiled code has to stay inside the
//! link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Identity crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/refused_endpoint_register_writes_nothing.rs`.
