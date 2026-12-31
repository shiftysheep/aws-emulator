// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it was a second driving, on a router this test
//! assembled, of a rule the OWNING crate pins over a wider table on a router its own test
//! target assembles.
//!
//! What it read: an `ECS Task State Change` envelope being routed by the CONTENT of the task it
//! carries — a pattern narrowed to `detail.lastStatus` `STOPPED` and a `detail.containers.exitCode`
//! delivered the stopped envelope of every task whose essential container ended with that status
//! and nothing else, a pattern naming another status delivered none of them, and a pattern
//! narrowed to `RUNNING` delivered the earlier envelope of each of those tasks, which carries no
//! `exitCode` on any container and a strictly lower `detail.version`.
//!
//! Where that rule is pinned, in the crate that owns the service publishing it
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`),
//! which mounts EventBridge and Amazon SQS beside Amazon ECS on one engine exactly as
//! `core/router/src/lib.rs` mounts them:
//!
//! * `task_exit_code_event_routing.rs` states the same rule and spans it over the exit statuses
//!   a container can end with, including the running envelope carrying no exit status at all and
//!   the `detail.version` of a later move being the higher one;
//! * `multi_container_exit_code_event_routing.rs` and `overridden_exit_code_event_routing.rs`
//!   read it for a task of several containers and for a status an override produced;
//! * `task_status_scoped_event_routing.rs` reads the status half of the same patterns.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a second driving
//! of a rule the owning crate already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that retired it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
