// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that `DisassociateChannelFlow` is served only to a caller that moderates
//! the channel or administers its app instance — the role Chime SDK Identity grants — and so
//! needed two of the service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/app_instance_admin_disassociates_a_channel_flow.rs`.
