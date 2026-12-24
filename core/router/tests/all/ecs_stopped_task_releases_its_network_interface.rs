// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target mounts, so it now lives there.
//!
//! What it read — that the elastic network interface an `awsvpc` task is allocated is an
//! Amazon VPC resource the task holds while it runs and Amazon ECS tears down with it, so the
//! attachment reaches the terminal `DELETED` and the interface it named is no longer one
//! Amazon EC2's own `DescribeNetworkInterfaces` reports — moved UNCHANGED, both rows (the task
//! the caller stopped and the task whose own work finished) and every assertion, to
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/\
//! stopped_task_interface_is_gone_from_ec2.rs`, where it drives the same two services over one
//! shared engine through that crate's own wire harness.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services the owning crate can mount itself costs that
//! budget for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
