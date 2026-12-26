// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that what an endpoint register's `ClientRequestToken` already bought is
//! answered BEFORE the Amazon Pinpoint application precondition that can refuse the call — so a
//! retry survives the application's deletion and a repeat with other members is the modelled
//! conflict — and so needed two of the service crates this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Identity crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/endpoint_register_retry_outlives_its_application.rs`.
