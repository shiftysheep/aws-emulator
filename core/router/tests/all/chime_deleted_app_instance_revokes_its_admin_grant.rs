// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that deleting an app instance in Chime SDK Identity revokes the
//! `AppInstanceAdmin` role Chime SDK Messaging honours for it, while another instance's grant
//! stands — and so needed two of the service crates this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/deleted_app_instance_revokes_its_admin_grant.rs`.
