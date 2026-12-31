// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, assertion for assertion, into the crate
//! that owns the services it drove.
//!
//! What it held — ONE Application Load Balancer listener fanning requests out to TWO Amazon ECS
//! services by the path a client asked for: each `forward` rule answering from its own target
//! group, the wildcard tail of a `path-pattern` reaching a document several segments deeper, a
//! path under neither pattern and the listener's root taking the default action, and a path
//! differing from a pattern only in case matching no rule because "the comparison is case
//! sensitive" — needs Amazon ECS, Amazon EC2 and Elastic Load Balancing v2 and nothing else.
//! This crate's own test target mounts all three already
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/default_network_alb_service.rs`
//! builds that very router, and `.../alb_published_address_dialled_by_a_client.rs` and
//! `.../alb_health_follows_the_container_server_port.rs` drive this same topology there), so it
//! moved into
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/alb_path_rules_fan_out_to_two_services.rs`,
//! row for row and assertion for assertion, built on the network and security-group fixtures
//! that crate already keeps rather than on a second copy of them — so nothing this file
//! asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose services are all
//! linked by ONE service crate's own test target belongs in that crate's test binary. The fixer
//! tool set that wrote this can write a file but not remove one; `automod` declares it as an
//! empty module, which runs no test, and the next change able to delete a path should delete it.
