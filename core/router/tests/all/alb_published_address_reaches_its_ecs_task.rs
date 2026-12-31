// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule its siblings already pin over the
//! same wiring, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it held: the address an Application Load Balancer publishes for an `awsvpc` Amazon ECS
//! service, dialled by the client that was handed it, with the rows varying how the client
//! addressed the load balancer (a dialled connection, the same authority as a `Host`, the
//! reserved path namespace) and which document it asked for (the page at the served root, one
//! deeper in the served directory, and a path the container holds nothing at), plus a desired
//! count scaled past one.
//!
//! Who holds that rule now:
//!
//! * [`crate::ecs_alb_serves_its_awsvpc_tasks_container`], the suite that OWNS this topology
//!   and every fixture this file called, drives the same five-service wiring — the husk beside
//!   this one ([`crate::alb_published_address_forwards_on_each_listener_port`]) already records
//!   that the two pinned it together;
//! * the same three documents, dialled at the published address of a load balancer a stack
//!   deployed, are rows of [`crate::cfn_deployed_ecs_alb_stack_routes_traffic_to_its_task`],
//!   case for case;
//! * that the published `DNSName` is an address a client dials AS IT STANDS, and that a
//!   published value names its OWN load balancer among several, are
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/published_dns_name_is_dialled_as_it_stands.rs` and
//!   [`crate::alb_published_address_names_its_own_load_balancer`].
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of a rule a
//! sibling already pins over the same wiring, through the heaviest harness in this target, is
//! where that reach is bought most cheaply. It asserts nothing, on purpose; the fixer tool set
//! that wrote this can write a file but not remove one, so the next change that can delete a
//! path should remove it.
