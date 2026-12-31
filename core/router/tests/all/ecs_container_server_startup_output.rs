// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving, over an Amazon EC2-launched host, of a
//! rule the OWNING crate pins in process.
//!
//! What it read: the startup output a container's own server writes as it comes up. That rule is
//! the container runtime's own, and the Amazon ECS crate pins it on a router its own test target
//! assembles — `tests/all/node_container_server.rs` for the server a container registers and what
//! it writes as it starts, `tests/all/container_image_session.rs` for what an image-declared
//! program produces, and `tests/all/alb_health_follows_the_container_server_port.rs` for the port
//! that server answers on.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
