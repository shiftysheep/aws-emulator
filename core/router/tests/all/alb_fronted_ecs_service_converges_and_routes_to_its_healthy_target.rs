// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the owning crates already pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: the canonical Application Load Balancer + `awsvpc` Amazon ECS topology
//! converging — the registration the service owes, the terminal verdict the checks reach for
//! it, and which registration of a mixed group a request is sent to.
//!
//! Who holds those rules now, each over a wider table:
//!
//! * that binding an `awsvpc` service into an `ip` group registers each running task at its own
//!   interface address on the bound container port, and that a client handed the published
//!   address is answered with that task's bytes, is
//!   [`crate::ecs_alb_serves_its_awsvpc_tasks_container`], the suite that OWNS this topology and
//!   every fixture this file called;
//! * that a registration never rests in a non-terminal state, and which `TargetHealth$Reason`
//!   code and description each verdict carries, is the owning crate's own, over the schedules
//!   and thresholds this file did not vary:
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/ungraded_target_health_is_initial.rs`,
//!   `.../both_health_verdicts_settle_at_any_schedule.rs`,
//!   `.../unhealthy_verdict_takes_its_run_of_checks.rs` and
//!   `.../target_health_description_blocks.rs`;
//! * that a group holding healthy and unhealthy registrations at once answers with a healthy
//!   target's bytes rather than the load balancer's own status for a target it cannot connect
//!   to is `.../alb_routes_below_the_minimum_healthy_targets.rs`.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of rules the
//! owning crates already pin, through the heaviest harness in this target, is where that reach
//! is bought most cheaply. It asserts nothing, on purpose; the fixer tool set that wrote this
//! can write a file but not remove one, so the next change that can delete a path should
//! remove it.
