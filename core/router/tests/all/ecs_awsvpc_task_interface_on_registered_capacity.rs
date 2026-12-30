// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, and every rule it read is read there.
//!
//! What it read — an `awsvpc` task placed on the capacity the ACCOUNT registers is allocated an
//! elastic network interface that Amazon EC2 holds, created in the subnet the launch named and
//! governed by the groups it gave it, attached while the task runs and gone once it has stopped
//! — is read in
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`, whose
//! harness mounts Amazon EC2 beside Amazon ECS over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (`ecs_wire::emulator_with_ec2`):
//!
//! * `ec2_hosted_task_placement.rs` launches a machine into a cluster, waits for the agent's
//!   registration and places `awsvpc` tasks on it, then reads Amazon EC2's own inventory for the
//!   interfaces that machine holds — its primary one plus one per task — and the copy past its
//!   interface budget;
//! * `awsvpc_interface_subnet_and_identity.rs` joins the attachment's `networkInterfaceId`,
//!   `privateIPv4Address`, `macAddress` and `subnetId` to the interface Amazon EC2 returns, over
//!   `StartTask` naming the host and `RunTask` letting Amazon ECS pick it, and over the subnet
//!   sizes and zones this suite varied;
//! * `agent_reported_interface_attach.rs` spans the two halves of the agent axis — a host whose
//!   container agent acknowledges the attach with `SubmitAttachmentStateChanges`, and one whose
//!   agent never reports — for both launch calls;
//! * `awsvpc_task_interface_is_one_per_attachment.rs` pins that Amazon EC2 holds exactly the
//!   interfaces the tasks' attachments report and never one more, for one launch and for
//!   several at once;
//! * `awsvpc_security_group_network_refusal.rs` and `awsvpc_task_public_address_class.rs` read
//!   the groups a launch names (one, two, none at all) and the address it asks for;
//! * `awsvpc_task_interface_release.rs` and `stopped_task_interface_is_gone_from_ec2.rs` read
//!   the other end: the interface is gone from Amazon EC2 and its address is back in its subnet
//!   once the task has stopped.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a suite that needs
//! no third service belongs in the crate that owns the rule.
