// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that only an `AppInstanceAdmin` promoted by Chime SDK Identity may ask
//! Chime SDK Messaging for ANOTHER identity's moderated channels, and so needed two of the
//! service crates this crate's one integration-test target links, whose compiled code has to
//! stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/app_instance_admin_reads_another_identitys_moderated_channels.rs`.
