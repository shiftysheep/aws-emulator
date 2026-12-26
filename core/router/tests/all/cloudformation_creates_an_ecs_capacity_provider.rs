// SPDX-License-Identifier: CC0-1.0

//! An intentionally EMPTY suite: it declares no items.
//!
//! The rule it drove — a resource type this emulator provisions is created in the service that
//! OWNS it, through that service's own API, under the identifier the stack publishes for it, and
//! an `AWS::ECS::CapacityProvider` is therefore reported by Amazon ECS under the provider's own
//! name and bound onto the ARN Amazon EC2 Auto Scaling minted for its group — is stated and
//! spanned by the CloudFormation crate's own suite of the same name,
//! `cloudformation_creates_an_ecs_capacity_provider.rs`, whose table covers the declaration's
//! own spellings (the name the template states or CloudFormation generates, managed scaling
//! enabled, disabled or absent, the tags, both template languages) and reads the provider back
//! through Amazon ECS and the group through Amazon EC2 Auto Scaling.
//!
//! That the provider so created is usable capacity over the front door a client dials is driven
//! beside it by [`crate::ecs_capacity_provider_estate_on_a_started_emulator`], on the STARTED
//! binary rather than on an in-process router.
//!
//! Nothing is asserted here on purpose: this crate's one integration-test target links every
//! service crate, and a second driving of a rule a sibling already pins over a wider table buys
//! nothing for the compiled code it would add.
