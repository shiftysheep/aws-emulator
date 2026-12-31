// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the owning crates already pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: that a listener's `forward` action carries the WHOLE request target — the path
//! as written and the query string beside it — to the Amazon ECS target it sends the request to,
//! rewriting neither.
//!
//! Who holds those rules now, each over a wider table:
//!
//! * that a `forward` rewrites no part of the request target, and what each routing action does
//!   to it, is the owning crate's own:
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/rule_routing_action_order.rs`, `.../rule_priority_response_transforms.rs` and
//!   `.../rule_transforms_and_fixed_response_content_type.rs`, which read the transforms an
//!   action does and does not apply;
//! * that the bytes a client gets back for the path it asked for are the `ip` registration's own,
//!   over the documents the container holds and the ones it does not, is
//!   [`crate::ecs_alb_serves_its_awsvpc_tasks_container`], the suite that OWNS this topology and
//!   every fixture this file called.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of rules the
//! owning crates already pin, through the heaviest harness in this target, is where that reach
//! is bought most cheaply. It asserts nothing, on purpose; the fixer tool set that wrote this
//! can write a file but not remove one, so the next change that can delete a path should
//! remove it.
