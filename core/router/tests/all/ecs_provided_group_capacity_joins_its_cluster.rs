// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! The rule that an Auto Scaling group a capacity provider binds is the capacity of the cluster
//! that provider is associated with is proven in the OWNING crate, where it needs no
//! CloudFormation and costs this binary nothing:
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/
//! provider_group_capacity_joins_its_cluster.rs`. The CloudFormation-declared estate over the
//! same capacity is already covered by `ecs_capacity_provider_stack_is_usable_for_run_task.rs`
//! and `ecs_cfn_asg_capacity_provider_runs_a_task.rs` beside this file.
