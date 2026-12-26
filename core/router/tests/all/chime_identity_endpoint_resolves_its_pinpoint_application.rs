// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a Chime SDK Identity endpoint register resolves the Amazon Pinpoint
//! APPLICATION its `ResourceArn` addresses against the service that owns applications, and it
//! stated the two-service harness its three sibling suites shared. Every one of them needed
//! only those two of the service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! Those rules now run, unchanged and over the same two services on one engine, in the Chime
//! SDK Identity crate's own test target, which links those two crates alone, beginning at
//! `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/endpoint_resolves_its_pinpoint_application.rs`,
//! which states the harness there.
