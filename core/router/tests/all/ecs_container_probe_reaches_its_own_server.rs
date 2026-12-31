// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving, over an Amazon EC2-launched host, of a
//! rule the OWNING crate pins in process.
//!
//! What it read: a container's own HTTP probe reaching the server that container runs. That rule
//! is the container runtime's own, and the Amazon ECS crate pins it on a router its own test
//! target assembles — `tests/all/container_health_checks.rs` for what a probe asks and the verdict
//! it earns, `tests/all/health_probe_clock_readings.rs` for when it asks,
//! `tests/all/alb_health_follows_the_container_server_port.rs` for the port it reaches and
//! `tests/all/node_container_server.rs` for the server that answers it. A probe reaches the
//! container's own server and no host outside the task, which `tests/all/container_health_checks.rs`
//! and `tests/all/container_program_not_performed.rs` read in process.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
