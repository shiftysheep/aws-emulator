// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate pins over a wider
//! table, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: an ECS service placed in EC2's own subnets reading its `awsvpcConfiguration`
//! back WHOLE — `securityGroups` reported as a list whether or not the request named one, with
//! none invented in place of the VPC's default group, and `assignPublicIp` carrying the
//! `create-service`/`update-service` default its own member doc gives it ("the default is
//! `DISABLED`") — beside the refusal an `awsvpc` revision launched with no network configuration
//! at all earns.
//!
//! Who holds that rule now: the ECS crate's own
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/\
//! awsvpc_configuration_store.rs`, which this file's own header already named as the suite that
//! tables the rule "over more shapes of configuration and over `CreateTaskSet` too". What this
//! file added beside it was that the subnet and security-group ids in each assertion are ones
//! Amazon EC2 minted on the same engine — a second driving of the same stored-record rule rather
//! than a rule of its own, the EC2 placement itself being spanned by the sibling suites that
//! remain ([`crate::ecs_awsvpc_network_membership`],
//! [`crate::ecs_awsvpc_subnets_across_connected_vpcs`],
//! [`crate::ecs_awsvpc_task_interface_in_the_ec2_view`] and
//! [`crate::ecs_awsvpc_task_interface_on_registered_capacity`], which read the interface an
//! `awsvpc` task is allocated out of Amazon EC2's own `DescribeNetworkInterfaces`).
//!
//! Why it is empty rather than absent: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A second
//! driving of a rule the owning crate pins over a wider table is where that reach is bought most
//! cheaply. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should remove the file. It asserts nothing, on purpose.
