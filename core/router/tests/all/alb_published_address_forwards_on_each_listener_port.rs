// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule its siblings and the owning crate
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it held: the address an Application Load Balancer publishes in front of an `awsvpc`
//! Amazon ECS task, dialled by the client that was handed it, with the rows varying the
//! LISTENER's `Port` and the port the task's container receives traffic on independently of
//! each other.
//!
//! Who holds that rule now, each over a wider table:
//!
//! * that the published `DNSName` is an address a client dials AS IT STANDS — a host this
//!   emulator answers at, carrying the port of that load balancer's own socket, whatever
//!   `Port` its listener was created with — is the owning crate's own, over five listener
//!   ports rather than this file's two:
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/published_dns_name_is_the_url_a_client_builds.rs` and
//!   `.../published_dns_name_is_dialled_as_it_stands.rs`;
//! * that a request sent to that address is performed by the listener's default `forward`
//!   action and answered with the bytes of the `ip` registration the group's own checks found
//!   `healthy` is [`crate::alb_published_address_reaches_its_ecs_task`] and
//!   [`crate::ecs_alb_serves_its_awsvpc_tasks_container`], over the same five-service wiring;
//! * that a published value names its OWN load balancer among several is
//!   [`crate::alb_published_address_names_its_own_load_balancer`], which still owns the two
//!   fixtures this file called (`serving_command_on`, `assert_published_authority`).
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of a rule a
//! sibling already pins over a wider table, through the heaviest harness in this target, is
//! where that reach is bought most cheaply. It asserts nothing, on purpose; the fixer tool set
//! that wrote this can write a file but not remove one, so the next change that can delete a
//! path should remove it.
