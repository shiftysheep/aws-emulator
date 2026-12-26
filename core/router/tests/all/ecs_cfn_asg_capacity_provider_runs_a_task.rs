// SPDX-License-Identifier: CC0-1.0

//! An intentionally EMPTY suite: it declares no items.
//!
//! The rule it drove — an Auto Scaling group a capacity provider binds onto is the cluster's
//! capacity whoever created the resources and however the launch names that cluster, so every
//! instance the group holds registers as an `ACTIVE`, agent-connected container instance
//! reporting that provider, a `capacityProviderStrategy` naming it lands an `EC2` task on one of
//! them that reaches `RUNNING`, and the estate is then torn down — is stated and spanned by
//! [`crate::ecs_capacity_provider_estate_on_a_started_emulator`], which drives the same estate
//! over the STARTED binary rather than over an in-process router, and by the Amazon ECS crate's
//! own `asg_backed_provider_capacity_runs_a_task.rs`, whose table spans HOW the launch configures
//! the container agent — including the row where it configures no cluster at all, so the
//! provider's association alone says which cluster the machine is capacity of.
//!
//! How the estate is DECLARED — the network the group launches into, who resolves the image, the
//! group's and the provider's optional properties, and the shape of the revision the strategy
//! places — is spanned beside those by the CloudFormation crate's own ten-row table
//! (`ecs_capacity_provider_stack_registers_its_container_instance.rs`), which deploys each shape
//! through CloudFormation's own calls and reads every value back through the owning service's API.
//!
//! Nothing is asserted here on purpose: this crate's one integration-test target links every
//! service crate, and a third driving of a rule two siblings already pin over wider tables buys
//! nothing for the compiled code it would add.
