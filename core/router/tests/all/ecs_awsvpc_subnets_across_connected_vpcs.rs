// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: a second driving of subnet rules the OWNING crates pin in
//! process, on a router this test assembled.
//!
//! What it read: the subnets an `awsvpc` placement may use across connected Amazon VPCs. Those
//! rules are Amazon ECS's and Amazon EC2's, and the Amazon ECS crate pins them on a router its own
//! test target assembles, with Amazon EC2 mounted beside Amazon ECS on one engine exactly as
//! `core/router/src/lib.rs` mounts them (`ecs_wire::emulator_with_ec2`):
//! `tests/all/awsvpc_subnet_vpc_agreement.rs` for the VPC a placement's subnets must agree on,
//! `tests/all/awsvpc_subnet_lookup_names_the_unheld_subnet.rs` for a subnet the account does not
//! hold, `tests/all/awsvpc_interface_subnet_and_identity.rs` for the interface a subnet carries and
//! `tests/all/awsvpc_configuration_bounds.rs` for how many subnets a configuration may name.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
