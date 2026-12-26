// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that every `Identity` Chime SDK Messaging reports carries the name the
//! `AppInstanceUser` or `AppInstanceBot` it names is registered under in Chime SDK Identity
//! — through a registration, a rename and a deletion — and so needed two of the service
//! crates this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/identity_name_projection.rs`.
