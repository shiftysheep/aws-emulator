// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving, over an Amazon EC2-launched host, of a
//! rule the OWNING crate pins in process.
//!
//! What it read: a container starting with the environment its IMAGE declares. That rule is the
//! container runtime's own, and the Amazon ECS crate pins it on a router its own test target
//! assembles — `tests/all/container_path_and_environment_programs.rs` (what the image's environment makes
//! available to a program), `tests/all/container_environment_files.rs` (the entries a definition
//! adds) and `tests/all/container_image_session.rs` (the image's own declarations).
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
