// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that Chime SDK Messaging answers the streaming-configuration surface
//! against the app instance Chime SDK Identity holds — refusing an ARN nothing created and
//! one the owner has deleted, each with the sentence that standing earns — and so needed two
//! of the service crates this crate's one integration-test target links, whose compiled code
//! has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/streaming_configurations_follow_their_app_instance.rs`.
//! The other half of that contract — the Kinesis stream a setting names — stays here, in
//! `chime_messaging_streaming_configurations_resolve_in_kinesis.rs`.
