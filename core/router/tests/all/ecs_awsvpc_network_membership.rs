// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving of network rules the OWNING crates pin in
//! process, on a router this test assembled.
//!
//! What it read: an `awsvpc` task's membership of the Amazon VPC network it was placed in — the
//! interface it is allocated, the subnet that holds it and the groups it carries. Those rules are
//! Amazon ECS's and Amazon EC2's, and the Amazon ECS crate pins them on a router its own test
//! target assembles, with Amazon EC2 mounted beside Amazon ECS on one engine exactly as
//! `core/router/src/lib.rs` mounts them (`ecs_wire::emulator_with_ec2`):
//! `tests/all/awsvpc_interface_subnet_and_identity.rs`,
//! `tests/all/awsvpc_subnet_vpc_agreement.rs`,
//! `tests/all/awsvpc_security_group_network_refusal.rs`,
//! `tests/all/awsvpc_task_eni_reachability.rs` and
//! `tests/all/awsvpc_task_interface_is_one_per_attachment.rs`.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
