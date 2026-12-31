// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the owning crates already pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: what the published address of an Application Load Balancer answers as its ONLY
//! registered Amazon ECS target is deregistered and registered again — the load balancer's own
//! status while the group holds no healthy registration, and the target's own bytes once the
//! registration is healthy again.
//!
//! Who holds those rules now, each over a wider table:
//!
//! * what a deregistration does to a registration's reported health, and over what span, is the
//!   owning crate's own:
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/target_deregistration_and_health_spans.rs`, with
//!   `.../ungraded_target_health_is_initial.rs` and
//!   `.../both_health_verdicts_settle_at_any_schedule.rs` for the verdicts a re-registration
//!   reaches;
//! * what a listener answers while its group holds no target it may send a request to, and what
//!   it answers once one is healthy, is `.../alb_routes_below_the_minimum_healthy_targets.rs`;
//! * that a client dialling the published address is answered with the bytes of the `ip`
//!   registration of an `awsvpc` task is [`crate::ecs_alb_serves_its_awsvpc_tasks_container`],
//!   the suite that OWNS this topology and every fixture this file called.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of rules the
//! owning crates already pin, through the heaviest harness in this target, is where that reach
//! is bought most cheaply. It asserts nothing, on purpose; the fixer tool set that wrote this
//! can write a file but not remove one, so the next change that can delete a path should
//! remove it.
