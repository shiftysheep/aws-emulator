// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that the `AppInstanceAdmin` role Chime SDK Identity grants is the one
//! Chime SDK Messaging reads for the two actions the model reserves for an administrator
//! (listing an account's PRIVATE channels, deleting a channel message), and it stated the
//! two-service harness — the router mounting both services on one engine, the reduced answer
//! and the bearer-carrying call — that the suites about the same hand-off shared. Every one of
//! them needed only those two of the service crates this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! Those rules now run, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, beginning at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/app_instance_admin_authorization.rs`,
//! which states the harness there.
