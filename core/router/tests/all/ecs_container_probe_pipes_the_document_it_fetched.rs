// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving, over an Amazon EC2-launched host, of a
//! rule the OWNING crate pins in process.
//!
//! What it read: the document a container's probe fetched being piped into the program that
//! consumed it. Both halves are the container runtime's own, and the Amazon ECS crate pins them on
//! a router its own test target assembles — `tests/all/container_health_checks.rs` and
//! `tests/all/health_probe_clock_readings.rs` for the probe, and
//! `tests/all/container_redirected_compound_commands.rs`,
//! `tests/all/container_word_field_splitting.rs` and `tests/all/container_cgi_endpoint.rs` for a
//! program reading what it was handed.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
