// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving, over an Amazon EC2-launched host, of a
//! rule the OWNING crate pins in process.
//!
//! What it read: the startup output of a server a container's IMAGE declares, delivered to the log
//! group its driver names. Both halves are owned by the Amazon ECS crate and pinned there on a
//! router its own test target assembles — `tests/all/node_container_server.rs` and
//! `tests/all/container_image_session.rs` for the image-declared server and what it writes as it
//! starts, and `tests/all/awslogs_task_runs_while_its_program_waits.rs` and
//! `tests/all/awslogs_logger_initialisation.rs` for the delivery of that output to CloudWatch
//! Logs, which that crate mounts beside Amazon ECS on one engine.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
