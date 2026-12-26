// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that the Amazon Pinpoint application id a register's `ResourceArn`
//! carries reaches Pinpoint's application reader as ONE escaped URI component, so the answer is
//! about the id the request named rather than about a prefix or a decoding of it — and so
//! needed two of the service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Identity crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/pinpoint_application_id_is_one_uri_component.rs`.
