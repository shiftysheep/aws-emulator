// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! The rule that an Auto Scaling group a capacity provider binds is the capacity of the cluster
//! that provider is associated with is proven in the OWNING crate, where it needs no
//! CloudFormation and costs this binary nothing:
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/
//! provider_group_capacity_joins_its_cluster.rs`. The CloudFormation-declared estate over the
//! same capacity is covered by
//! [`crate::ecs_capacity_provider_estate_on_a_started_emulator`], which drives it over the
//! STARTED binary, and by the CloudFormation crate's own table over how such an estate is
//! declared (`ecs_capacity_provider_stack_registers_its_container_instance.rs`).
