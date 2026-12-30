// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, and every rule it read is read there.
//!
//! What it read — the elastic network interface an `awsvpc` task runs on is ONE resource that
//! Amazon EC2 holds, so the `networkInterfaceId` the task's attachment reports names an
//! interface `DescribeNetworkInterfaces` returns whose address, subnet, MAC, VPC, status,
//! groups and type are the attachment's own, its subnet holds one address fewer per running
//! task, a delete of it is refused while the task runs, and once the task has stopped the
//! interface is gone and its address is back — is read in
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`, whose
//! harness mounts Amazon EC2 beside Amazon ECS over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (`ecs_wire::emulator_with_ec2`):
//!
//! * `awsvpc_interface_subnet_and_identity.rs` joins the attachment's `networkInterfaceId`,
//!   `privateIPv4Address`, `macAddress` and `subnetId` to the interface Amazon EC2 returns, over
//!   both calls that place such a task and over the subnet sizes and zones this suite varied;
//! * `awsvpc_subnet_vpc_agreement.rs` reads the VPC the interface's subnet belongs to;
//! * `awsvpc_task_interface_is_one_per_attachment.rs` pins that Amazon EC2 holds exactly the
//!   interfaces the tasks' attachments report and never one more, for one launch and for
//!   several at once;
//! * `awsvpc_task_public_address_class.rs` reads the public address a launch asks for
//!   (`ENABLED`, `DISABLED`, the member left out) on the interface Amazon EC2 holds, and
//!   `awsvpc_security_group_network_refusal.rs` the groups it names (one, two, none at all);
//! * `awsvpc_task_interface_release.rs` and `stopped_task_interface_is_gone_from_ec2.rs` read
//!   the other end: the interface is gone from Amazon EC2, the address is back in its subnet and
//!   the groups it held are releasable once the task has stopped;
//! * `ec2_hosted_task_placement.rs` reads the same interface on the capacity the account
//!   registers — the machine's own inventory holding its primary interface plus one per
//!   `awsvpc` task on it.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a suite that needs
//! no third service belongs in the crate that owns the rule.
