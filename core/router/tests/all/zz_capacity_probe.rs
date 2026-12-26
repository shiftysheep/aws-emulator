// SPDX-License-Identifier: CC0-1.0

//! An intentionally EMPTY suite: it declares no items.
//!
//! The rule it would otherwise drive — an Auto Scaling group-backed capacity provider a
//! CloudFormation stack declares is the cluster's capacity over the front door a client dials,
//! and a placement routed through it lands a `RUNNING`, `EC2` task on the instance that provider
//! registered — is stated and spanned by
//! [`crate::ecs_capacity_provider_stack_is_usable_for_run_task`], which drives the estate on the
//! assembled emulator; the way the estate is DECLARED is spanned by the CloudFormation crate's
//! `ecs_capacity_provider_stack_registers_its_container_instance.rs`, and a run that names
//! neither a strategy nor a launch type — placed through the cluster's own default strategy — by
//! the ECS crate's `default_capacity_provider_strategy_placement.rs`.
//!
//! Nothing is asserted here on purpose: this crate's one integration-test target links every
//! service crate, and a second driving of a rule a sibling already pins over a wider table buys
//! nothing for the compiled code it would add.
