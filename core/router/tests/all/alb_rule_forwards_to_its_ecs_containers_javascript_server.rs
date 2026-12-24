// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the assembled router, of rules the crates that own
//! them already pin.
//!
//! What it held: a listener rule's `forward` to the `ip` target an Amazon ECS task occupies,
//! answered by the JavaScript server that task's CONTAINER runs — the method the program branches
//! on, the paths it routes (a document and its media type, a status with a JSON document of its
//! own, and a route it has none for), a request carrying no header for the rule to match, and a
//! health-check path answered outside the group's `Matcher`.
//!
//! Each half is pinned by the crate that owns it. That a container whose `command` names a
//! JavaScript runtime over a program RUNS it, and that the server the program registers is what
//! the task's own address answers with — over both forms the program may take and the statuses,
//! media types and documents its handler produces — is
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/node_container_server.rs`,
//! beside that crate's `tests/all/alb_published_address_dialled_by_a_client.rs`, which dials the
//! address the load balancer published and reads the target's own answer, and
//! `tests/all/alb_health_follows_the_container_server_port.rs`, which settles a registration on
//! what the container answers a check with. That a listener's RULES decide which group a request is
//! forwarded to, with the default action answering a request no rule matched, is
//! [`crate::alb_path_rules_fan_out_to_two_ecs_services`]. So nothing this file asserted is
//! unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release refuses
//! to link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release. A suite whose three services are all linked by ONE
//! service crate's own test target, driving rules that crate already pins, is where that reach is
//! bought most cheaply. The fixer tool set that wrote this can write a file but not remove one;
//! `automod` declares it as an empty module, which runs no test, and the next change able to delete
//! a path should delete it.
